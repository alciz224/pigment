//! Phase 8, F3 : une grosse école simulée, construite par les **vrais services** (pas de SQL
//! direct), puis les lectures lourdes chronométrées contre des seuils (D-054).
//!
//! Hors de `cargo test` (trop long) : `scripts/mesurer.sh`. La base `pigment_grosse_ecole`
//! est gardée d'un passage à l'autre (les migrations nouvelles s'y appliquent : on mesure
//! l'effet d'un index sans tout reconstruire) ; `PIGMENT_REBATIR=1` la refait.
//!
//! Taille par défaut **[HYPOTHÈSE]** : une grande école primaire de Conakry, 6 niveaux × 10
//! classes × 50 élèves = 3 000 élèves, 8 matières, un trimestre de notes (devoir et
//! composition), d'appels (un par demi-journée de classe, 2 à 3 absents) et de paiements.
//! `PIGMENT_CLASSES` (par niveau) et `PIGMENT_ELEVES` (par classe) la changent.

mod commun;

use std::time::{Duration, Instant};

use coeur::annee::calendrier::{
    DemandeCalendrier, DemandePeriode, ouvrir_calendrier, poser_periode,
};
use coeur::annee::classes::{DemandeClasse, attribuer, creer_classe};
use coeur::annee::programme::{DemandeProgramme, poser_programme};
use coeur::annee::{DemandeAnnee, ouvrir_annee};
use coeur::assiduite::appel::{DemandeAppel, LigneAppel, Quand, faire_l_appel};
use coeur::assiduite::{ReglagesAssiduite, regler_assiduite};
use coeur::base::{self, Serveur};
use coeur::contexte::Contexte;
use coeur::etablissement::structure::{DemandeEnseignant, creer_enseignant};
use coeur::evaluation::notes::{LigneNote, saisir_notes};
use coeur::evaluation::{DemandeEvaluation, DemandePonderation, creer_evaluation, ponderer};
use coeur::finances::caisse::{DemandePaiement, encaisser};
use coeur::finances::eleves::rattraper_frais;
use coeur::finances::impayes::{DemandePolitique, poser_politique};
use coeur::finances::{
    DemandeTarif, DemandeTypeFrais, accepter_modes, declarer_type_frais, poser_echeancier,
    poser_tarif,
};
use coeur::scolarite::import::{DemandeImport, importer_eleves};
use domaine::enums::{
    CategorieFrais, Consequence, DemiJournee, ModeAppel, StatutNote, TypeAbsence,
};
use domaine::finances::{Echeance, Ligne};
use domaine::id::{
    AnneeScolaireId, AppareilId, AttributionId, CalendrierPeriodeId, ClasseId, EcoleId,
    EvaluationId, FraisId, InscriptionId, UtilisateurId,
};
use sqlx::PgPool;
use time::macros::date;
use time::{Date, Weekday};
use uuid::Uuid;

const NIVEAUX: [&str; 6] = ["CP1", "CP2", "CE1", "CE2", "CM1", "CM2"];
const MATIERES: [(&str, &str); 8] = [
    ("MATH", "4"),
    ("FR", "4"),
    ("HIST", "1"),
    ("GEO", "1"),
    ("ECM", "1"),
    ("SVT", "2"),
    ("ANG", "1"),
    ("EPS", "1"),
];
const NOMS: [&str; 20] = [
    "Diallo",
    "Bah",
    "Barry",
    "Sow",
    "Camara",
    "Condé",
    "Keïta",
    "Touré",
    "Sylla",
    "Soumah",
    "Bangoura",
    "Cissé",
    "Kouyaté",
    "Traoré",
    "Baldé",
    "Kaba",
    "Fofana",
    "Doumbouya",
    "Haba",
    "Loua",
];
const PRENOMS: [&str; 20] = [
    "Mamadou",
    "Fatoumata",
    "Ibrahima",
    "Mariama",
    "Alpha",
    "Aïssatou",
    "Ousmane",
    "Kadiatou",
    "Thierno",
    "Hawa",
    "Sekou",
    "Djenabou",
    "Lansana",
    "Oumou",
    "Moussa",
    "Binta",
    "Abdoulaye",
    "Nènè",
    "Facinet",
    "Fanta",
];
const DEBUT_T1: Date = date!(2026 - 10 - 01);
const FIN_T1: Date = date!(2026 - 12 - 20);

/// Un tirage pseudo-aléatoire reproductible (même école à chaque construction).
fn tirage(n: u64) -> u64 {
    let mut x = n
        .wrapping_mul(0x9E37_79B9_7F4A_7C15)
        .wrapping_add(0x2545_F491_4F6C_DD1D);
    x ^= x >> 31;
    x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^ (x >> 29)
}

fn taille(nom: &str, defaut: usize) -> usize {
    std::env::var(nom)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(defaut)
}

/// Ce qu'il faut garder de la construction pour mesurer.
#[derive(serde::Serialize, serde::Deserialize, Clone)]
struct Ecole {
    ecole: Uuid,
    directeur: Uuid,
    appareil: Uuid,
    annee: Uuid,
    t1: Uuid,
    classes: Vec<Uuid>,
    eleves: usize,
}

impl Ecole {
    fn ctx(&self) -> Contexte {
        Contexte {
            ecole_id: EcoleId(self.ecole),
            utilisateur_id: UtilisateurId(self.directeur),
            appareil_id: AppareilId(self.appareil),
            geste: None,
        }
    }
}

fn jours_de_classe() -> Vec<Date> {
    let mut jours = Vec::new();
    let mut j = date!(2026 - 10 - 05);
    while j <= date!(2026 - 12 - 18) {
        if !matches!(j.weekday(), Weekday::Saturday | Weekday::Sunday) {
            jours.push(j);
        }
        j = j.next_day().expect("jour");
    }
    jours
}

/// Fait tourner `travail` sur chaque élément, `largeur` à la fois.
async fn en_parallele<T, F, Fut>(elements: Vec<T>, largeur: usize, travail: F)
where
    T: Send + 'static,
    F: Fn(T) -> Fut + Send + Sync + Clone + 'static,
    Fut: std::future::Future<Output = ()> + Send + 'static,
{
    let mut file = tokio::task::JoinSet::new();
    for e in elements {
        if file.len() >= largeur {
            file.join_next().await.expect("tâche").expect("tâche");
        }
        let t = travail.clone();
        file.spawn(async move { t(e).await });
    }
    while let Some(r) = file.join_next().await {
        r.expect("tâche");
    }
}

async fn construire(pool: &PgPool) -> Ecole {
    let par_niveau = taille("PIGMENT_CLASSES", 10);
    let par_classe = taille("PIGMENT_ELEVES", 50);
    let debut = Instant::now();
    let etape = |nom: &str| println!("  {:>6.1} s  {nom}", debut.elapsed().as_secs_f64());

    let ctx = commun::installer(pool).await;
    let annee = ouvrir_annee(
        pool,
        &ctx,
        &DemandeAnnee {
            annee: "2026-2027".into(),
            date_debut: DEBUT_T1,
            date_fin: date!(2027 - 06 - 30),
        },
    )
    .await
    .expect("année")
    .id;
    let calendrier = ouvrir_calendrier(
        pool,
        &ctx,
        annee,
        &DemandeCalendrier {
            cycle: "PRIMAIRE".into(),
            type_periode: "TRIMESTRIEL".into(),
            base_notation: Some("20".into()),
            afficher_rang: true,
        },
    )
    .await
    .expect("calendrier");
    let mut t1 = None;
    for (code, d, f) in [
        ("T1", DEBUT_T1, FIN_T1),
        ("T2", date!(2027 - 01 - 05), date!(2027 - 03 - 31)),
        ("T3", date!(2027 - 04 - 06), date!(2027 - 06 - 30)),
    ] {
        let p = poser_periode(
            pool,
            &ctx,
            calendrier,
            &DemandePeriode {
                periode: code.into(),
                date_debut: d,
                date_fin: f,
                poids: None,
            },
        )
        .await
        .expect("période");
        t1.get_or_insert(p);
    }
    let t1 = t1.expect("T1");
    for (t, poids) in [("DEVOIR", "1"), ("COMPO", "2")] {
        ponderer(
            pool,
            &ctx,
            &DemandePonderation {
                annee,
                cycle: "PRIMAIRE".into(),
                type_evaluation: t.into(),
                poids: poids.into(),
            },
        )
        .await
        .expect("pondérer");
    }

    // Finances avant les élèves : leurs frais naissent à l'inscription.
    declarer_type_frais(
        pool,
        &ctx,
        &DemandeTypeFrais {
            code: "SCOLARITE".into(),
            libelle: "Scolarité".into(),
            categorie: CategorieFrais::Scolarite,
            obligatoire: true,
        },
    )
    .await
    .expect("type de frais");
    let tarif = poser_tarif(
        pool,
        &ctx,
        &DemandeTarif {
            annee,
            type_frais: "SCOLARITE".into(),
            cycle: None,
            niveau: None,
            montant: 900_000,
        },
    )
    .await
    .expect("tarif");
    let e = |libelle: &str, date_limite: Date| Echeance {
        libelle: libelle.into(),
        date_limite,
        montant: 300_000,
    };
    poser_echeancier(
        pool,
        &ctx,
        tarif.id,
        tarif.version,
        &[
            e("Octobre", date!(2026 - 10 - 31)),
            e("Janvier", date!(2027 - 01 - 31)),
            e("Avril", date!(2027 - 04 - 30)),
        ],
    )
    .await
    .expect("échéancier");
    accepter_modes(pool, &ctx, &["ESPECES".into(), "ORANGE_MONEY".into()])
        .await
        .expect("modes");
    // Alerte dès 15 jours de retard ; 4 demi-journées non justifiées par trimestre.
    poser_politique(
        pool,
        &ctx,
        &DemandePolitique {
            annee,
            consequence: Consequence::Alerte,
            type_frais: None,
            jours_apres_echeance: 15,
            montant_minimum: None,
        },
    )
    .await
    .expect("politique");
    let version: i64 = sqlx::query_scalar("SELECT version FROM annee_scolaire WHERE id = $1")
        .bind(annee.0)
        .fetch_one(pool)
        .await
        .expect("version");
    regler_assiduite(
        pool,
        &ctx,
        annee,
        version,
        &ReglagesAssiduite {
            mode_appel: ModeAppel::DemiJournee,
            delai_justification_jours: 3,
            seuil_alerte_absences: Some(4),
            afficher_absences_bulletin: true,
            transmettre_absences_transfert: true,
        },
    )
    .await
    .expect("assiduité");
    etape("année, calendrier, finances");

    // Programme, classes, enseignants, attributions.
    let mut classes: Vec<(ClasseId, &str, String)> = Vec::new();
    let mut attributions: Vec<(ClasseId, AttributionId)> = Vec::new();
    for niveau in NIVEAUX {
        let mut lignes = Vec::new();
        for (matiere, coefficient) in MATIERES {
            lignes.push(
                poser_programme(
                    pool,
                    &ctx,
                    annee,
                    &DemandeProgramme {
                        niveau: niveau.into(),
                        serie: None,
                        matiere: matiere.into(),
                        coefficient: coefficient.into(),
                        heures_semaine: "3".into(),
                        type_salle: None,
                    },
                )
                .await
                .expect("programme"),
            );
        }
        let specialiste = creer_enseignant(
            pool,
            &ctx,
            &DemandeEnseignant {
                nom: format!("Kourouma {niveau}"),
                prenom: "Sekou".into(),
                matricule: None,
                sexe: None,
                telephone: None,
                compte: None,
            },
        )
        .await
        .expect("spécialiste");
        for k in 0..par_niveau {
            let lettre = char::from(b'A' + k as u8);
            let nom = format!("{niveau} {lettre}");
            let classe = creer_classe(
                pool,
                &ctx,
                annee,
                &DemandeClasse {
                    niveau: niveau.into(),
                    serie: None,
                    nom: nom.clone(),
                    salle: None,
                    titulaire: None,
                },
            )
            .await
            .expect("classe");
            let titulaire = creer_enseignant(
                pool,
                &ctx,
                &DemandeEnseignant {
                    nom: NOMS[(classes.len() * 7) % NOMS.len()].into(),
                    prenom: format!("{} {nom}", PRENOMS[classes.len() % PRENOMS.len()]),
                    matricule: None,
                    sexe: None,
                    telephone: None,
                    compte: None,
                },
            )
            .await
            .expect("titulaire");
            for (j, p) in lignes.iter().enumerate() {
                let qui = if MATIERES[j].0 == "ANG" || MATIERES[j].0 == "EPS" {
                    specialiste
                } else {
                    titulaire
                };
                attributions.push((
                    classe,
                    attribuer(pool, &ctx, classe, *p, qui)
                        .await
                        .expect("attribution"),
                ));
            }
            classes.push((classe, niveau, nom));
        }
    }
    etape("programme, classes, enseignants, attributions");

    // Élèves : un fichier par classe, importé comme le ferait le secrétariat (D-027).
    let mut numero = 0u64;
    for (_, niveau, nom) in &classes {
        let mut csv =
            String::from("Nom;Prénom;Sexe;Date de naissance;Niveau;Classe;Tuteur;Téléphone\n");
        for _ in 0..par_classe {
            numero += 1;
            let h = tirage(numero);
            let famille = NOMS[(h % 20) as usize];
            let prenom = PRENOMS[((h >> 8) % 20) as usize];
            let sexe = if (h >> 16).is_multiple_of(2) {
                "M"
            } else {
                "F"
            };
            let an = 2020 - NIVEAUX.iter().position(|n| n == niveau).expect("niveau") as i64;
            let jour = 1 + (h >> 20) % 28;
            let mois = 1 + (h >> 28) % 12;
            let parent = PRENOMS[((h >> 36) % 20) as usize];
            csv.push_str(&format!(
                "{famille};{prenom} {numero};{sexe};{jour:02}/{mois:02}/{an};{niveau};{nom};{parent} {famille};62{numero:07}\n"
            ));
        }
        let r = importer_eleves(
            pool,
            &ctx,
            &DemandeImport {
                annee: Some(annee),
                nom_fichier: format!("{nom}.csv"),
                contenu: csv.into_bytes(),
                ..DemandeImport::default()
            },
            None,
        )
        .await
        .expect("import");
        assert_eq!(r.inscrits.len(), par_classe, "{nom} : {:?}", r.messages);
    }
    rattraper_frais(pool, &ctx, annee).await.expect("frais");
    etape("élèves importés");

    // Notes : un devoir et une composition par matière et par classe, toutes saisies.
    let membres: Vec<(ClasseId, Vec<InscriptionId>)> = {
        let lignes: Vec<(Uuid, Uuid)> = sqlx::query_as(
            "SELECT i.classe_id, i.id FROM inscription i
              WHERE i.annee_scolaire_id = $1 AND i.classe_id IS NOT NULL AND i.deleted_at IS NULL
              ORDER BY i.classe_id, i.id",
        )
        .bind(annee.0)
        .fetch_all(pool)
        .await
        .expect("inscriptions");
        let mut m: Vec<(ClasseId, Vec<InscriptionId>)> = Vec::new();
        for (c, i) in lignes {
            match m.last_mut() {
                Some((dc, v)) if dc.0 == c => v.push(InscriptionId(i)),
                _ => m.push((ClasseId(c), vec![InscriptionId(i)])),
            }
        }
        m
    };
    let eleves: usize = membres.iter().map(|(_, v)| v.len()).sum();
    let notes: Vec<(AttributionId, Vec<InscriptionId>, u64)> = attributions
        .iter()
        .enumerate()
        .map(|(k, (c, a))| {
            let v = membres
                .iter()
                .find(|(mc, _)| mc == c)
                .map(|(_, v)| v.clone())
                .unwrap_or_default();
            (*a, v, k as u64)
        })
        .collect();
    let p = pool.clone();
    en_parallele(notes, 8, move |(a, v, k)| {
        let pool = p.clone();
        async move {
            for (t, jour) in [
                ("DEVOIR", date!(2026 - 11 - 06)),
                ("COMPO", date!(2026 - 12 - 11)),
            ] {
                let e: EvaluationId = creer_evaluation(
                    &pool,
                    &ctx,
                    &DemandeEvaluation {
                        attribution: a,
                        type_evaluation: t.into(),
                        libelle: format!("{t} du premier trimestre"),
                        date: jour,
                        note_sur: "20".into(),
                        compte_dans_moyenne: true,
                    },
                )
                .await
                .expect("évaluation");
                let lignes: Vec<LigneNote> = v
                    .iter()
                    .enumerate()
                    .map(|(n, i)| {
                        let h =
                            tirage(k * 1000 + n as u64 + if t == "COMPO" { 500_000 } else { 0 });
                        if h.is_multiple_of(40) {
                            LigneNote {
                                inscription: *i,
                                statut: StatutNote::Absent,
                                valeur: None,
                                version: None,
                            }
                        } else {
                            LigneNote {
                                inscription: *i,
                                statut: StatutNote::Notee,
                                valeur: Some(format!("{}.{}", 4 + h % 16, (h >> 8) % 4 * 25)),
                                version: None,
                            }
                        }
                    })
                    .collect();
                let b = saisir_notes(&pool, &ctx, e, &lignes).await.expect("notes");
                assert!(b.refus.is_empty(), "{:?}", b.refus);
            }
        }
    })
    .await;
    etape("notes du premier trimestre");

    // Appels : chaque matin de classe, deux ou trois absents ou retards.
    let jours = jours_de_classe();
    let p = pool.clone();
    en_parallele(membres.clone(), 8, move |(classe, v)| {
        let pool = p.clone();
        let jours = jours.clone();
        async move {
            for (d, jour) in jours.iter().enumerate() {
                let h = tirage(classe.0.as_u128() as u64 ^ d as u64);
                // Deux ou trois élèves distincts, le premier en retard.
                let mut choisis: Vec<InscriptionId> = Vec::new();
                for k in 0..2 + h % 2 {
                    let i = v[(tirage(h + k) % v.len() as u64) as usize];
                    if !choisis.contains(&i) {
                        choisis.push(i);
                    }
                }
                let manquants: Vec<LigneAppel> = choisis
                    .iter()
                    .enumerate()
                    .map(|(k, i)| LigneAppel {
                        inscription: *i,
                        genre: if k == 0 {
                            TypeAbsence::Retard
                        } else {
                            TypeAbsence::Absence
                        },
                        minutes_retard: (k == 0).then_some(15),
                        heure_depart: None,
                        commentaire: None,
                    })
                    .collect();
                faire_l_appel(
                    &pool,
                    &ctx,
                    Quand::Rattrapage(*jour),
                    &DemandeAppel {
                        classe,
                        demi_journee: DemiJournee::Matin,
                        attribution: None,
                        moment: None,
                        manquants,
                    },
                )
                .await
                .expect("appel");
            }
        }
    })
    .await;
    etape("appels du trimestre");

    // Paiements : presque tous la première tranche, la moitié aussi la deuxième, quelques-uns
    // rien (les impayés). Un reçu par élève et par versement, à la caisse de l'école.
    let frais: Vec<(Uuid, i64)> = sqlx::query_as(
        "SELECT f.id, f.montant_initial FROM frais_du f
          JOIN inscription i ON i.id = f.inscription_id
         WHERE i.annee_scolaire_id = $1 AND f.deleted_at IS NULL ORDER BY f.id",
    )
    .bind(annee.0)
    .fetch_all(pool)
    .await
    .expect("frais");
    let p = pool.clone();
    let travaux: Vec<(usize, Uuid)> = frais.into_iter().map(|(f, _)| f).enumerate().collect();
    en_parallele(travaux, 8, move |(n, f)| {
        let pool = p.clone();
        async move {
            let h = tirage(n as u64 + 7_000_000);
            let versements = match h % 10 {
                0 => 0,
                1..=4 => 1,
                _ => 2,
            };
            for v in 0..versements {
                let jour = if v == 0 {
                    date!(2026 - 10 - 01).saturating_add(time::Duration::days((h % 40) as i64))
                } else {
                    date!(2026 - 12 - 01).saturating_add(time::Duration::days((h % 15) as i64))
                };
                encaisser(
                    &pool,
                    &ctx,
                    &DemandePaiement {
                        annee,
                        date: Some(jour),
                        montant: 300_000,
                        mode: if h.is_multiple_of(3) {
                            "ORANGE_MONEY"
                        } else {
                            "ESPECES"
                        }
                        .into(),
                        reference: h.is_multiple_of(3).then(|| format!("OM{n:08}{v}")),
                        payeur: format!("Parent {n}"),
                        tuteur: None,
                        lignes: vec![Ligne {
                            frais: FraisId(f),
                            montant: 300_000,
                        }],
                    },
                )
                .await
                .expect("paiement");
            }
        }
    })
    .await;
    etape("paiements");

    Ecole {
        ecole: ctx.ecole_id.0,
        directeur: ctx.utilisateur_id.0,
        appareil: ctx.appareil_id.0,
        annee: annee.0,
        t1: t1.0,
        classes: classes.iter().map(|(c, _, _)| c.0).collect(),
        eleves,
    }
}

struct Mesure {
    nom: &'static str,
    duree: Duration,
    seuil: Duration,
    lignes: usize,
}

/// La meilleure de trois exécutions (la première réchauffe le cache, comme au bureau après la
/// première ouverture de l'écran).
macro_rules! mesurer {
    ($mesures:ident, $nom:literal, $seuil_ms:literal, $appel:expr) => {{
        let mut meilleure = Duration::MAX;
        let mut lignes = 0;
        for _ in 0..3 {
            let debut = Instant::now();
            let r = $appel.await.expect($nom);
            meilleure = meilleure.min(debut.elapsed());
            lignes = Compter::compter(&r);
        }
        $mesures.push(Mesure {
            nom: $nom,
            duree: meilleure,
            seuil: Duration::from_millis($seuil_ms),
            lignes,
        });
    }};
}

trait Compter {
    fn compter(&self) -> usize;
}
impl<T> Compter for Vec<T> {
    fn compter(&self) -> usize {
        self.len()
    }
}
macro_rules! un {
    ($($t:ty),*) => { $(impl Compter for $t { fn compter(&self) -> usize { 1 } })* };
}
un!(
    coeur::evaluation::lecture::ResultatsDeClasse,
    coeur::evaluation::periodes::BilanCloture,
    coeur::finances::compte::Compte,
    coeur::finances::caisse::Caisse,
    coeur::assiduite::lecture::Compteurs,
    coeur::scolarite::repartition::Effectifs,
    coeur::evaluation::decisions::DecisionsDeClasse
);
impl Compter for coeur::vues::liste::ListeEleves {
    fn compter(&self) -> usize {
        self.lignes.len()
    }
}
impl Compter for coeur::accueil::Aujourdhui {
    fn compter(&self) -> usize {
        self.cartes.len()
    }
}
impl Compter for coeur::vues::FeuilleDAppel {
    fn compter(&self) -> usize {
        self.lignes.len()
    }
}
impl Compter for coeur::vues::carnet::Carnet {
    /// Les feuilles de toute la quinzaine.
    fn compter(&self) -> usize {
        let groupes = self.jours.iter().flat_map(|j| &j.groupes);
        groupes.map(|g| g.feuilles.len()).sum()
    }
}
impl Compter for coeur::vues::FicheEleve {
    fn compter(&self) -> usize {
        1
    }
}
impl Compter for coeur::vues::rentree::EcranRentree {
    fn compter(&self) -> usize {
        self.etapes().count()
    }
}

#[tokio::test]
#[ignore = "long : scripts/mesurer.sh"]
async fn une_grosse_ecole_reste_rapide() {
    let racine = std::env::var("DATABASE_URL").expect("DATABASE_URL");
    let (serveur_pg, _) = racine.rsplit_once('/').expect("adresse");
    let nom = "pigment_grosse_ecole";
    let admin = PgPool::connect(&format!("{serveur_pg}/postgres"))
        .await
        .expect("admin");
    let fichier =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/grosse-ecole.json");
    let existe: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_database WHERE datname = $1)")
            .bind(nom)
            .fetch_one(&admin)
            .await
            .expect("bases");
    let rebatir =
        std::env::var("PIGMENT_REBATIR").is_ok_and(|v| v == "1") || !existe || !fichier.exists();
    if rebatir {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "DROP DATABASE IF EXISTS {nom} WITH (FORCE)"
        )))
        .execute(&admin)
        .await
        .expect("drop");
        sqlx::query(sqlx::AssertSqlSafe(format!("CREATE DATABASE {nom}")))
            .execute(&admin)
            .await
            .expect("create");
    }
    let pool = base::ouvrir(&format!("{serveur_pg}/{nom}"), Serveur::Ecole)
        .await
        .expect("base");
    let ecole: Ecole = if rebatir {
        println!("Construction de la grosse école :");
        let e = construire(&pool).await;
        std::fs::write(&fichier, serde_json::to_string(&e).expect("json")).expect("écrire");
        sqlx::query("ANALYZE")
            .execute(&pool)
            .await
            .expect("analyze");
        e
    } else {
        serde_json::from_str(&std::fs::read_to_string(&fichier).expect("lire")).expect("json")
    };
    mesurer_tout(&pool, &ecole).await;
}

/// L'enseignant qui a le plus de cours, et combien ; la base se garde : son compte aussi.
async fn le_plus_charge(pool: &PgPool, ctx: &Contexte) -> (Contexte, usize) {
    let (enseignant, compte, cours): (Uuid, Option<Uuid>, i64) = sqlx::query_as(
        "SELECT e.id, e.utilisateur_id, count(*)
           FROM enseignant e JOIN attribution a ON a.enseignant_id = e.id AND a.deleted_at IS NULL
          GROUP BY e.id ORDER BY count(*) DESC, e.id LIMIT 1",
    )
    .fetch_one(pool)
    .await
    .expect("enseignant");
    let compte = match compte {
        Some(c) => domaine::id::UtilisateurId(c),
        None => {
            let c = commun::membre(pool, ctx, "enseignant.mesure", "enseignant")
                .await
                .utilisateur_id;
            sqlx::query("UPDATE enseignant SET utilisateur_id = $2 WHERE id = $1")
                .bind(enseignant)
                .bind(c.0)
                .execute(pool)
                .await
                .expect("son compte");
            c
        }
    };
    let prof = Contexte {
        utilisateur_id: compte,
        ..*ctx
    };
    (prof, cours as usize)
}

async fn mesurer_tout(pool: &PgPool, e: &Ecole) {
    use coeur::assiduite::lecture as assiduite;
    use coeur::evaluation::{bulletins, decisions, lecture as evaluation, periodes};
    use coeur::finances::{caisse, compte, impayes};
    use coeur::scolarite::{lecture as scolarite, repartition};

    let ctx = e.ctx();
    let annee = AnneeScolaireId(e.annee);
    let t1 = CalendrierPeriodeId(e.t1);
    let classe = ClasseId(e.classes[e.classes.len() / 2]);
    let une: Uuid = sqlx::query_scalar(
        "SELECT id FROM inscription WHERE classe_id = $1 AND deleted_at IS NULL ORDER BY id LIMIT 1",
    )
    .bind(classe.0)
    .fetch_one(pool)
    .await
    .expect("inscription");
    let une = InscriptionId(une);
    let evaluation_id: Uuid = sqlx::query_scalar(
        "SELECT e.id FROM evaluation e JOIN attribution a ON a.id = e.attribution_id
          WHERE a.classe_id = $1 AND e.deleted_at IS NULL ORDER BY e.id LIMIT 1",
    )
    .bind(classe.0)
    .fetch_one(pool)
    .await
    .expect("évaluation");
    let cloturee: bool =
        sqlx::query_scalar("SELECT cloturee FROM calendrier_periode WHERE id = $1")
            .bind(e.t1)
            .fetch_one(pool)
            .await
            .unwrap_or(false);
    let jour = date!(2026 - 11 - 17);

    let mut m: Vec<Mesure> = Vec::new();
    mesurer!(
        m,
        "élèves de l'année (liste complète)",
        1500,
        scolarite::inscriptions(pool, &ctx, annee, scolarite::Filtre::Toutes)
    );
    mesurer!(
        m,
        "élèves d'une classe",
        300,
        scolarite::inscriptions(pool, &ctx, annee, scolarite::Filtre::Classe(classe))
    );
    mesurer!(
        m,
        "recherche d'un élève (« diallo »)",
        500,
        scolarite::rechercher_eleves(pool, &ctx, "diallo")
    );
    mesurer!(
        m,
        "recherche d'un tuteur (« bah »)",
        500,
        scolarite::tuteurs(pool, &ctx, "bah")
    );
    mesurer!(
        m,
        "effectifs par classe",
        500,
        repartition::effectifs(pool, &ctx, annee)
    );
    mesurer!(
        m,
        "feuille de notes d'une évaluation",
        300,
        evaluation::feuille_de_notes(pool, &ctx, EvaluationId(evaluation_id))
    );
    let vue = coeur::vues::cloture::DemandeCloture {
        periode: Some(t1),
        groupe: None,
    };
    let debut = Instant::now();
    let ecran = coeur::vues::cloture::ecran_cloture(pool, &ctx, &vue, date!(2026 - 12 - 27))
        .await
        .expect("écran de clôture");
    m.push(Mesure {
        nom: "écran « Clôturer la période »",
        duree: debut.elapsed(),
        seuil: Duration::from_secs(2),
        lignes: ecran.classes.len(),
    });
    let vue = coeur::vues::bulletins::DemandeBulletins {
        classe: Some(classe),
        periode: Some(t1),
        ..Default::default()
    };
    let le = date!(2026 - 12 - 27);
    let debut = Instant::now();
    let ecran = coeur::vues::bulletins::ecran_bulletins(pool, &ctx, &vue, le)
        .await
        .expect("écran des bulletins");
    m.push(Mesure {
        nom: "écran « Bulletins »",
        duree: debut.elapsed(),
        seuil: Duration::from_secs(1),
        lignes: ecran.lignes.len(),
    });
    let debut = Instant::now();
    let feuilles = coeur::vues::bulletins::feuilles(pool, &ctx, &vue, le)
        .await
        .expect("feuilles");
    m.push(Mesure {
        nom: "les bulletins d'une classe à imprimer",
        duree: debut.elapsed(),
        seuil: Duration::from_secs(1),
        lignes: feuilles.len(),
    });
    let vue = coeur::vues::moyennes::DemandeMoyennes {
        classe: Some(classe),
        periode: Some(t1),
        ..Default::default()
    };
    let ecran = coeur::vues::moyennes::ecran_moyennes(pool, &ctx, &vue, date!(2026 - 12 - 27));
    let debut = Instant::now();
    let ecran = ecran.await.expect("écran des moyennes");
    m.push(Mesure {
        nom: "écran « Moyennes de la classe »",
        duree: debut.elapsed(),
        seuil: Duration::from_secs(1),
        lignes: ecran.lignes.len(),
    });
    if !cloturee {
        mesurer!(
            m,
            "moyennes provisoires d'une classe",
            1000,
            evaluation::moyennes_provisoires(pool, &ctx, classe, t1)
        );
        mesurer!(
            m,
            "préparer la clôture du trimestre",
            5000,
            periodes::preparer_cloture(pool, &ctx, t1)
        );
        let debut = Instant::now();
        let b = periodes::cloturer_periode(pool, &ctx, t1, true)
            .await
            .expect("clôture");
        m.push(Mesure {
            nom: "clôturer le trimestre (tous les bulletins)",
            duree: debut.elapsed(),
            seuil: Duration::from_secs(20),
            lignes: b.bulletins as usize,
        });
    }
    mesurer!(
        m,
        "bulletins d'une classe",
        1000,
        bulletins::bulletins(pool, &ctx, classe, t1)
    );
    mesurer!(
        m,
        "décisions de fin d'année d'une classe",
        2000,
        decisions::preparer_decisions(pool, &ctx, classe)
    );
    mesurer!(
        m,
        "compte d'un élève",
        300,
        compte::compte(pool, &ctx, une, jour)
    );
    mesurer!(
        m,
        "impayés de l'école",
        1500,
        impayes::impayes(pool, &ctx, annee, jour)
    );
    mesurer!(
        m,
        "aujourd'hui du directeur (D-057)",
        2000,
        coeur::accueil::aujourdhui(pool, &ctx, jour)
    );
    mesurer!(
        m,
        "assistant de rentrée",
        300,
        coeur::vues::rentree::rentree(pool, &ctx, Default::default(), jour)
    );
    mesurer!(
        m,
        "feuille d'appel d'une classe (D-058)",
        300,
        coeur::vues::feuille_d_appel(pool, &ctx, classe, jour, None, None, None)
    );
    // D-119 : le pire téléphone, celui de la direction, avec toutes les classes et deux semaines.
    mesurer!(
        m,
        "carnet du téléphone, toute l'école (D-119)",
        1_500,
        coeur::vues::carnet::carnet(pool, &ctx, jour)
    );
    let carnet = coeur::vues::carnet::carnet(pool, &ctx, jour)
        .await
        .expect("carnet");
    println!(
        "carnet de toute l'école : {} Ko",
        serde_json::to_vec(&carnet).expect("json").len() / 1024
    );
    // D-121 : le téléphone de l'enseignant qui a le plus de cours, avec toutes ses notes.
    let (prof, cours) = le_plus_charge(pool, &ctx).await;
    mesurer!(
        m,
        "carnet d'un enseignant et ses notes (D-121)",
        1_500,
        coeur::vues::carnet::carnet(pool, &prof, jour)
    );
    let carnet = coeur::vues::carnet::carnet(pool, &prof, jour)
        .await
        .expect("carnet");
    let notes = carnet.notes.as_ref().expect("ses notes");
    assert_eq!(notes.cours.len(), cours);
    println!(
        "carnet d'un enseignant de {cours} cours : {} Ko, dont {} Ko de notes",
        serde_json::to_vec(&carnet).expect("json").len() / 1024,
        serde_json::to_vec(notes).expect("json").len() / 1024
    );
    let eleve_une: Uuid = sqlx::query_scalar("SELECT eleve_id FROM inscription WHERE id = $1")
        .bind(une.0)
        .fetch_one(pool)
        .await
        .expect("élève");
    mesurer!(
        m,
        "fiche d'un élève (D-058)",
        300,
        coeur::vues::fiche_eleve(pool, &ctx, domaine::id::EleveId(eleve_une), jour)
    );
    mesurer!(
        m,
        "liste des élèves, en retard de paiement (D-064)",
        1500,
        coeur::vues::liste::liste_eleves(
            pool,
            &ctx,
            &coeur::vues::liste::Filtres {
                groupe: Some(coeur::vues::liste::Groupe::EnRetard),
                ..Default::default()
            },
            jour
        )
    );
    mesurer!(
        m,
        "caisse du jour",
        500,
        caisse::caisse_du_jour(pool, &ctx, annee, date!(2026 - 10 - 15))
    );
    mesurer!(
        m,
        "paiements d'un mois",
        1500,
        caisse::paiements(
            pool,
            &ctx,
            annee,
            date!(2026 - 10 - 01),
            date!(2026 - 10 - 31)
        )
    );
    mesurer!(
        m,
        "classes sans appel ce jour",
        500,
        assiduite::classes_sans_appel(pool, &ctx, annee, jour)
    );
    mesurer!(
        m,
        "compteurs d'absence d'un élève",
        300,
        assiduite::compteurs_eleve(pool, &ctx, une, DEBUT_T1, FIN_T1)
    );
    mesurer!(
        m,
        "élèves au-dessus du seuil d'absences",
        3000,
        assiduite::eleves_au_dessus_du_seuil(pool, &ctx, annee, DEBUT_T1, FIN_T1)
    );
    mesurer!(
        m,
        "journal : une page de 2 000 (synchronisation)",
        1500,
        coeur::journal::depuis(pool, 0, 2000)
    );

    // Première synchronisation (ou restauration) : tout le journal, page par page.
    let debut = Instant::now();
    let (mut seq, mut lignes) = (0, 0);
    loop {
        let page = coeur::journal::depuis(pool, seq, 2000)
            .await
            .expect("journal");
        let Some(dernier) = page.last() else { break };
        seq = dernier.seq;
        lignes += page.len();
    }
    m.push(Mesure {
        nom: "journal entier, page par page (première synchro)",
        duree: debut.elapsed(),
        seuil: Duration::from_secs(15),
        lignes,
    });

    let volumes: Vec<(String, i64)> = sqlx::query_as(
        "SELECT relname::text, n_live_tup FROM pg_stat_user_tables
          WHERE relname IN ('inscription','note','absence','appel','paiement','bulletin',
                            'journal_modification','tuteur','evaluation','frais_du')
          ORDER BY n_live_tup DESC",
    )
    .fetch_all(pool)
    .await
    .expect("volumes");
    println!(
        "\nÉcole : {} élèves, {} classes.",
        e.eleves,
        e.classes.len()
    );
    for (t, n) in volumes {
        println!("  {t:<22} {n:>9} lignes");
    }
    println!(
        "\n{:<52} {:>9} {:>9} {:>7}",
        "Lecture", "durée", "seuil", "lignes"
    );
    let mut trop_lent = Vec::new();
    for x in &m {
        let ok = x.duree <= x.seuil;
        println!(
            "{:<52} {:>7} ms {:>6} ms {:>7} {}",
            x.nom,
            x.duree.as_millis(),
            x.seuil.as_millis(),
            x.lignes,
            if ok { "" } else { "TROP LENT" }
        );
        if !ok {
            trop_lent.push(x.nom);
        }
    }

    // Les parcours séquentiels des grandes tables : un index manque-t-il ?
    let parcours: Vec<(String, i64, i64)> = sqlx::query_as(
        "SELECT relname::text, seq_scan, seq_tup_read FROM pg_stat_user_tables
          WHERE n_live_tup > 5000 AND seq_scan > 0 ORDER BY seq_tup_read DESC LIMIT 10",
    )
    .fetch_all(pool)
    .await
    .expect("parcours");
    println!("\nParcours complets des grandes tables (depuis le dernier ANALYZE) :");
    for (t, n, lus) in parcours {
        println!("  {t:<22} {n:>6} parcours, {lus:>12} lignes lues");
    }
    assert!(trop_lent.is_empty(), "trop lent : {trop_lent:?}");
}
