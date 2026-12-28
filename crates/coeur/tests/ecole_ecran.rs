//! B34 (D-093) : l'écran « L'école ».

mod commun;

use coeur::Famille;
use coeur::annee::classes::{DemandeClasse, ModificationClasse, creer_classe, modifier_classe};
use coeur::annee::programme::{DemandeProgramme, poser_programme};
use coeur::annee::{DemandeAnnee, ouvrir_annee};
use coeur::emploi_du_temps::jour::{Changement, DemandeModification, modifier_seance};
use coeur::emploi_du_temps::seances::{Place, deplacer_seance};
use coeur::emploi_du_temps::{DemandeVersion, creer_version, publier_version};
use coeur::etablissement::structure::{self, DemandeEcole, DemandeSalle};
use coeur::scolarite::eleves::{DemandeInscription, EleveAInscrire, EtatCivil, inscrire};
use coeur::vues::ecole::{
    CycleLigne, EcranEcole, SalleLigne, ajouter_cycle, ajouter_salles, changer_salle, corriger,
    ecran_ecole, retirer_cycle, retirer_salle, situer,
};
use commun::edt::{numero, place, publiee};
use commun::notes::*;
use commun::{cloturer_d_office, compter, executer, installer, membre};
use domaine::enums::{Sexe, StatutJuridique, TypeEnseignement, TypeSalle};
use domaine::id::{ClasseId, SalleId, SeanceId, VersionEmploiDuTempsId};
use sqlx::PgPool;
use time::Date;
use time::macros::date;

fn salle(nom: &str) -> DemandeSalle {
    DemandeSalle {
        nom: nom.into(),
        capacite: None,
        type_salle: TypeSalle::Ordinaire,
        partageable: false,
    }
}

async fn voir(pool: &PgPool, m: &Monde) -> EcranEcole {
    ecran_ecole(pool, &m.ctx).await.expect("écran")
}

fn cycle<'a>(e: &'a EcranEcole, code: &str) -> &'a CycleLigne {
    e.cycles.iter().find(|c| c.cycle == code).expect("cycle")
}

fn la<'a>(e: &'a EcranEcole, nom: &str) -> &'a SalleLigne {
    e.salles
        .iter()
        .flat_map(|g| &g.salles)
        .find(|s| s.nom == nom)
        .expect("salle")
}

async fn mettre(pool: &PgPool, m: &Monde, classe: ClasseId, nom: &str, salle: Option<SalleId>) {
    let v = compter(
        pool,
        &format!("SELECT version FROM classe WHERE id = '{}'", classe.0),
    )
    .await;
    modifier_classe(
        pool,
        &m.ctx,
        classe,
        v,
        &ModificationClasse {
            nom: nom.into(),
            salle,
            titulaire: None,
        },
    )
    .await
    .expect("classe");
}

/// L'écran et la base disent la même chose : retenue affichée ⇔ retrait refusé.
async fn retrait(pool: &PgPool, m: &Monde, nom: &str) -> Result<EcranEcole, String> {
    let e = voir(pool, m).await;
    let s = la(&e, nom);
    let r = retirer_salle(pool, &m.ctx, s.salle, s.version).await;
    assert_eq!(s.retenue.is_some(), r.is_err(), "{:?}", s.retenue);
    r.map_err(|e| e.code().to_owned())
}

fn lycee(matiere: &str) -> DemandeProgramme {
    DemandeProgramme {
        niveau: "TERMINALE".into(),
        serie: None,
        matiere: matiere.into(),
        coefficient: "4".into(),
        heures_semaine: "5".into(),
        type_salle: None,
    }
}

#[sqlx::test(migrations = false)]
async fn une_ecole_neuve(pool: PgPool) {
    let ctx = installer(&pool).await;
    let e = ecran_ecole(&pool, &ctx).await.expect("écran");
    assert_eq!(e.resume, "1 cycle · 0 salle");
    assert_eq!((e.lieu, e.localite), (None, None));
    assert!(e.rien_salles.is_some() && e.salles.is_empty());
    // Sans année ouverte, rien à y poser ; le seul cycle, inutilisé, se retire.
    let p = e
        .cycles
        .iter()
        .find(|c| c.cycle == "PRIMAIRE")
        .expect("primaire");
    assert!(p.offert && p.a_faire.is_none() && p.retenu.is_none());
    assert_eq!(e.types_salle[0].noms[..2], ["Salle 1", "Salle 2"]);
    assert_eq!(e.types_salle[2].noms[0], "Laboratoire");
    assert!(e.types_salle.iter().filter(|t| t.partageable).count() == 1);
}

#[sqlx::test(migrations = false)]
async fn nom_et_lieu(pool: PgPool) {
    let m = preparer(&pool).await;
    let e = voir(&pool, &m).await;
    assert_eq!(e.regions.len(), 8);
    let conakry = e
        .regions
        .iter()
        .find(|r| r.libelle == "Conakry")
        .expect("Conakry");
    assert_eq!(conakry.communes.len(), 5);
    let ratoma = conakry
        .communes
        .iter()
        .find(|c| c.libelle == "Ratoma")
        .expect("Ratoma");
    let q = ratoma
        .quartiers
        .iter()
        .find(|q| q.libelle == "Hamdallaye")
        .expect("Hamdallaye");
    let avant = e.version;
    let e = situer(&pool, &m.ctx, Some(&q.code), avant)
        .await
        .expect("situer");
    assert_eq!(e.lieu.as_deref(), Some("Hamdallaye, Ratoma, Conakry"));
    assert_eq!(e.localite.as_ref(), Some(&q.code));
    // Un autre poste n'écrase pas ce qui vient d'être écrit.
    let d = DemandeEcole {
        nom: "  Groupe   scolaire Le Savoir ".into(),
        statut: StatutJuridique::Prive,
        enseignement: TypeEnseignement::FrancoArabe,
    };
    assert_eq!(
        code(corriger(&pool, &m.ctx, &d, avant).await),
        "MODIFIEE_ENTRE_TEMPS"
    );
    let e = corriger(&pool, &m.ctx, &d, e.version)
        .await
        .expect("corriger");
    assert_eq!(e.identite.nom, "Groupe scolaire Le Savoir");
    assert_eq!(
        e.identite.detail,
        "École privée · enseignement franco-arabe"
    );
    assert_eq!(e.lieu.as_deref(), Some("Hamdallaye, Ratoma, Conakry"));
    let vide = DemandeEcole {
        nom: " ".into(),
        ..d.clone()
    };
    assert_eq!(
        code(corriger(&pool, &m.ctx, &vide, e.version).await),
        "CHAMP_OBLIGATOIRE"
    );
    let e = situer(&pool, &m.ctx, None, e.version)
        .await
        .expect("retirer");
    assert_eq!(e.lieu, None);
    // Chacun selon ses droits : sans `ecole.situer`, les salles seulement.
    let censeur = membre(&pool, &m.ctx, "622000777", "censeur").await;
    let vu = ecran_ecole(&pool, &censeur).await.expect("censeur");
    assert!(!vu.peut_situer && vu.peut_salles && vu.regions.is_empty());
    assert_eq!(
        code(corriger(&pool, &censeur, &d, e.version).await),
        "INTERDIT"
    );
    assert_eq!(
        code(ajouter_cycle(&pool, &censeur, "LYCEE").await),
        "INTERDIT"
    );
    assert_eq!(code(ecran_ecole(&pool, &m.prof).await), "INTERDIT");
    assert_eq!(
        code(ajouter_salles(&pool, &m.prof, &[salle("X")]).await),
        "INTERDIT"
    );
}

#[sqlx::test(migrations = false)]
async fn les_cycles(pool: PgPool) {
    let m = preparer(&pool).await;
    let e = voir(&pool, &m).await;
    let p = cycle(&e, "PRIMAIRE");
    assert!(
        p.detail.ends_with(" · 2 classes, 3 élèves en 2026-2027"),
        "{}",
        p.detail
    );
    assert_eq!(p.a_faire, None);
    assert_eq!(
        p.retenu.as_deref(),
        Some("Des élèves y sont inscrits en 2026-2027.")
    );
    assert!(!cycle(&e, "LYCEE").offert && cycle(&e, "LYCEE").a_faire.is_none());

    let e = ajouter_cycle(&pool, &m.ctx, "COLLEGE")
        .await
        .expect("collège");
    assert_eq!(e.fait.as_deref(), Some("Collège : l'école le propose."));
    assert_eq!(e.ensuite, cycle(&e, "COLLEGE").a_faire);
    assert_eq!(
        e.ensuite.expect("suite").phrase,
        "Pas encore de périodes en 2026-2027."
    );
    // Ajouté par erreur : il se retire.
    let e = retirer_cycle(&pool, &m.ctx, "COLLEGE")
        .await
        .expect("retiré");
    assert!(!cycle(&e, "COLLEGE").offert);
    ajouter_cycle(&pool, &m.ctx, "COLLEGE")
        .await
        .expect("repris");
    // Un élève inscrit avant tout calendrier retient le cycle.
    inscrire(
        &pool,
        &m.ctx,
        &DemandeInscription {
            annee: m.annee,
            eleve: EleveAInscrire::Nouveau(EtatCivil {
                nom: "Barry".into(),
                prenom: "Alpha".into(),
                sexe: Sexe::Masculin,
                date_naissance: Some(date!(2013 - 03 - 02)),
                lieu_naissance: None,
                nom_pere: None,
                nom_mere: None,
            }),
            niveau: "7E".into(),
            serie: None,
            date_entree: None,
            redoublant: false,
        },
    )
    .await
    .expect("inscrire");
    let e = voir(&pool, &m).await;
    assert_eq!(
        cycle(&e, "COLLEGE").retenu.as_deref(),
        Some("Des élèves y sont inscrits en 2026-2027.")
    );
    assert_eq!(
        code(retirer_cycle(&pool, &m.ctx, "COLLEGE").await),
        "CYCLE_UTILISE"
    );
}

/// Un cycle retiré après la clôture ne revient pas avec le programme de l'an passé (E-139).
#[sqlx::test(migrations = false)]
async fn un_cycle_retire_ne_revient_pas(pool: PgPool) {
    let m = preparer(&pool).await;
    ajouter_cycle(&pool, &m.ctx, "LYCEE").await.expect("lycée");
    poser_programme(&pool, &m.ctx, m.annee, &lycee("MATH"))
        .await
        .expect("programme");
    let e = voir(&pool, &m).await;
    assert_eq!(
        cycle(&e, "LYCEE").retenu.as_deref(),
        Some("Il a des périodes ou un programme en 2026-2027.")
    );
    cloturer_d_office(&pool, m.annee.0).await;
    retirer_cycle(&pool, &m.ctx, "LYCEE").await.expect("retiré");
    let a = ouvrir_annee(
        &pool,
        &m.ctx,
        &DemandeAnnee {
            annee: "2027-2028".into(),
            date_debut: date!(2027 - 10 - 01),
            date_fin: date!(2028 - 06 - 30),
        },
    )
    .await
    .expect("année suivante");
    assert_eq!(a.programme_reconduit, 2, "le primaire seulement");
    assert_eq!(
        code(poser_programme(&pool, &m.ctx, a.id, &lycee("MATH")).await),
        "CYCLE_NON_PROPOSE"
    );
}

#[sqlx::test(migrations = false)]
async fn plusieurs_salles(pool: PgPool) {
    let m = preparer(&pool).await;
    let e = ajouter_salles(
        &pool,
        &m.ctx,
        &["Salle 10", "Salle 2", "Salle 1"].map(salle),
    )
    .await
    .expect("salles");
    assert_eq!(e.fait.as_deref(), Some("3 salles ajoutées."));
    assert_eq!(
        e.ensuite.as_ref().map(|r| r.ecran),
        Some("reglages.classes")
    );
    assert_eq!(e.salles[0].titre, "3 salles de classe");
    let noms: Vec<&str> = e.salles[0].salles.iter().map(|s| s.nom.as_str()).collect();
    assert_eq!(noms, ["Salle 1", "Salle 2", "Salle 10"]);
    assert_eq!(e.types_salle[0].noms[..2], ["Salle 3", "Salle 4"]);
    // Toutes ou aucune, et le refus dit laquelle.
    let r = ajouter_salles(&pool, &m.ctx, &[salle("Salle 3"), salle("SALLE 2")])
        .await
        .expect_err("déjà là");
    assert_eq!(r.code(), "SALLE_NOM_DEJA_UTILISE");
    assert_eq!(r.famille(), Famille::Metier);
    assert!(r.to_string().contains("« SALLE 2 »"), "{r}");
    assert_eq!(
        code(ajouter_salles(&pool, &m.ctx, &[salle("A"), salle("a")]).await),
        "SALLE_NOM_DEJA_UTILISE"
    );
    assert_eq!(
        code(ajouter_salles(&pool, &m.ctx, &[]).await),
        "AUCUNE_SALLE"
    );
    assert_eq!(compter(&pool, "SELECT count(*) FROM salle").await, 3);
    let terrain = DemandeSalle {
        type_salle: TypeSalle::Sport,
        partageable: true,
        ..salle("Stade")
    };
    let e = ajouter_salles(&pool, &m.ctx, &[terrain])
        .await
        .expect("stade");
    assert_eq!(e.ensuite, None);
    assert_eq!(e.salles[1].titre, "1 terrain de sport");
    assert_eq!(la(&e, "Stade").detail, "plusieurs classes à la fois");
    assert_eq!(la(&e, "Stade").usage, "Libre");
}

#[sqlx::test(migrations = false)]
async fn une_salle_et_ses_classes(pool: PgPool) {
    let m = preparer(&pool).await;
    let petite = DemandeSalle {
        capacite: Some(2),
        ..salle("Salle 1")
    };
    let e = ajouter_salles(&pool, &m.ctx, &[petite.clone(), salle("Salle 2")])
        .await
        .expect("salles");
    let (s1, v1) = (la(&e, "Salle 1").salle, la(&e, "Salle 1").version);
    mettre(&pool, &m, m.cm2a, "CM2 A", Some(s1)).await;
    mettre(&pool, &m, m.cm2b, "CM2 B", Some(s1)).await;
    let e = voir(&pool, &m).await;
    assert_eq!(la(&e, "Salle 1").usage, "CM2 A et CM2 B");
    assert_eq!(
        la(&e, "Salle 1").a_savoir,
        [
            "2 classes ont cette salle : à des heures différentes, ou à corriger.",
            "Plus d'élèves que de places : CM2 A (3)."
        ]
    );
    assert_eq!(
        retrait(&pool, &m, "Salle 1").await,
        Err("SALLE_UTILISEE".into())
    );
    // Assez de places : reste à dire que deux classes l'ont. Une version périmée est refusée.
    let grande = DemandeSalle {
        capacite: Some(3),
        ..petite
    };
    let e = changer_salle(&pool, &m.ctx, s1, v1, &grande)
        .await
        .expect("modifier");
    assert_eq!(
        la(&e, "Salle 1").a_savoir,
        ["2 classes ont cette salle : à des heures différentes, ou à corriger."]
    );
    assert_eq!(la(&e, "Salle 1").detail, "3 places");
    assert_eq!(
        code(changer_salle(&pool, &m.ctx, s1, v1, &grande).await),
        "MODIFIEE_ENTRE_TEMPS"
    );
    mettre(&pool, &m, m.cm2a, "CM2 A", None).await;
    mettre(&pool, &m, m.cm2b, "CM2 B", None).await;
    assert_eq!(
        code(retirer_salle(&pool, &m.ctx, s1, v1).await),
        "MODIFIEE_ENTRE_TEMPS"
    );
    let e = retrait(&pool, &m, "Salle 1").await.expect("retirée");
    assert_eq!(e.salles[0].titre, "1 salle de classe");
    // Le nom est libre de nouveau ; rien n'est effacé ; elle ne reprend pas de classe.
    ajouter_salles(&pool, &m.ctx, &[salle("Salle 1")])
        .await
        .expect("même nom");
    assert_eq!(compter(&pool, "SELECT count(*) FROM salle").await, 3);
    let e = commun::refus(
        &pool,
        &format!(
            "UPDATE classe SET salle_id = '{}' WHERE id = '{}'",
            s1.0, m.cm2a.0
        ),
    )
    .await;
    assert_eq!(e.code(), "SALLE_RETIREE");
    // Une salle qui n'a servi qu'à une année close se retire, et l'année close la cite encore.
    let e = voir(&pool, &m).await;
    mettre(&pool, &m, m.cm2a, "CM2 A", Some(la(&e, "Salle 2").salle)).await;
    cloturer_d_office(&pool, m.annee.0).await;
    retrait(&pool, &m, "Salle 2").await.expect("année close");
    assert_eq!(
        compter(
            &pool,
            "SELECT count(*) FROM classe WHERE salle_id IS NOT NULL"
        )
        .await,
        1
    );
}

struct Edt {
    v: VersionEmploiDuTempsId,
    a: SeanceId,
}

/// Une version publiée à partir d'une autre, le cours de maths de CM2 A dans `salle`.
async fn suite(
    pool: &PgPool,
    m: &Monde,
    de: VersionEmploiDuTempsId,
    debut: Date,
    salle: Option<SalleId>,
) -> Edt {
    let v = creer_version(
        pool,
        &m.ctx,
        &DemandeVersion {
            annee: m.annee,
            libelle: format!("Dès le {debut}"),
            date_debut: debut,
            copier_de: Some(de),
            motif: Some("Salle".into()),
        },
    )
    .await
    .expect("version")
    .id;
    let a = SeanceId(
        sqlx::query_scalar("SELECT id FROM seance WHERE version_id = $1 AND heure_debut = '08:00'")
            .bind(v.0)
            .fetch_one(pool)
            .await
            .expect("séance"),
    );
    let p = Place {
        salle,
        ..place(pool, 1, "08:00").await
    };
    deplacer_seance(pool, &m.ctx, a, &p).await.expect("salle");
    Edt { v, a }
}

async fn publier(pool: &PgPool, m: &Monde, v: VersionEmploiDuTempsId) {
    publier_version(pool, &m.ctx, v, numero(pool, v).await)
        .await
        .expect("publier");
}

#[sqlx::test(migrations = false)]
async fn une_salle_et_l_emploi_du_temps(pool: PgPool) {
    let m = preparer(&pool).await;
    let p = publiee(&pool, &m).await;
    let e = ajouter_salles(&pool, &m.ctx, &[salle("Labo"), salle("Atelier")])
        .await
        .expect("salles");
    let (labo, atelier) = (la(&e, "Labo").salle, la(&e, "Atelier").salle);
    // Une version en préparation retient déjà la salle.
    let deux = suite(&pool, &m, p.version, date!(2026 - 10 - 12), Some(labo)).await;
    assert_eq!(
        la(&voir(&pool, &m).await, "Labo").usage,
        "Utilisée par l'emploi du temps"
    );
    assert_eq!(
        retrait(&pool, &m, "Labo").await,
        Err("SALLE_UTILISEE".into())
    );
    publier(&pool, &m, deux.v).await;
    assert_eq!(
        la(&voir(&pool, &m).await, "Labo").usage,
        "1 cours par semaine"
    );
    assert_eq!(
        retrait(&pool, &m, "Labo").await,
        Err("SALLE_UTILISEE".into())
    );
    // Un changement passé ne retient pas ; un changement à venir, si.
    for (jour, retenue) in [
        (date!(2026 - 10 - 19), false),
        (date!(2027 - 06 - 28), true),
    ] {
        // Le jour réel du test peut avoir dépassé la seconde date.
        let retenue = retenue && time::OffsetDateTime::now_utc().date() <= jour;
        modifier_seance(
            &pool,
            &m.ctx,
            &DemandeModification {
                seance: deux.a,
                date: jour,
                changement: Changement::ChangementSalle { salle: atelier },
                motif: "Travaux".into(),
                absence: None,
            },
        )
        .await
        .expect("changement");
        assert_eq!(
            la(&voir(&pool, &m).await, "Atelier").retenue.is_some(),
            retenue
        );
        if retenue {
            assert_eq!(
                retrait(&pool, &m, "Atelier").await,
                Err("SALLE_UTILISEE".into())
            );
        }
    }
    // La version suivante ne met plus rien au labo : l'ancienne, finie, ne retient plus.
    let trois = suite(&pool, &m, deux.v, date!(2026 - 10 - 26), None).await;
    publier(&pool, &m, trois.v).await;
    executer(
        &pool,
        "ALTER TABLE version_emploi_du_temps DISABLE TRIGGER USER",
    )
    .await;
    // Encore valable ces jours-ci : elle retient.
    let fin = |f: &str| {
        format!(
            "UPDATE version_emploi_du_temps SET date_fin = {f} WHERE id = '{}'",
            deux.v.0
        )
    };
    executer(
        &pool,
        "ALTER TABLE version_emploi_du_temps DROP CONSTRAINT version_emploi_du_temps_chevauchement",
    )
    .await;
    executer(&pool, &fin("current_date + 1")).await;
    assert_eq!(
        retrait(&pool, &m, "Labo").await,
        Err("SALLE_UTILISEE".into())
    );
    executer(&pool, &fin("DATE '2026-10-25'")).await;
    executer(
        &pool,
        "ALTER TABLE version_emploi_du_temps ENABLE TRIGGER USER",
    )
    .await;
    retrait(&pool, &m, "Labo").await.expect("retirée");
    // Repartir de l'ancienne version : le cours revient dans la salle de sa classe.
    let v = creer_version(
        &pool,
        &m.ctx,
        &DemandeVersion {
            annee: m.annee,
            libelle: "Comme avant".into(),
            date_debut: date!(2027 - 01 - 04),
            copier_de: Some(deux.v),
            motif: Some("Retour".into()),
        },
    )
    .await
    .expect("copie");
    assert_eq!(v.seances_copiees, 3);
    assert_eq!(
        compter(
            &pool,
            &format!(
                "SELECT count(*) FROM seance WHERE version_id = '{}' AND salle_id IS NOT NULL",
                v.id.0
            )
        )
        .await,
        0
    );
}

/// Deux classes au même moment dans une salle devenue non partageable : dit, jamais refusé.
#[sqlx::test(migrations = false)]
async fn deux_classes_en_meme_temps(pool: PgPool) {
    let m = preparer(&pool).await;
    let p = publiee(&pool, &m).await;
    let cour = DemandeSalle {
        partageable: true,
        ..salle("Cour")
    };
    let e = ajouter_salles(&pool, &m.ctx, std::slice::from_ref(&cour))
        .await
        .expect("cour");
    let (id, v) = (la(&e, "Cour").salle, la(&e, "Cour").version);
    mettre(&pool, &m, m.cm2a, "CM2 A", Some(id)).await;
    mettre(&pool, &m, m.cm2b, "CM2 B", Some(id)).await;
    let e = changer_salle(&pool, &m.ctx, id, v, &salle("Cour"))
        .await
        .expect("une seule classe");
    assert_eq!(
        la(&e, "Cour").a_savoir,
        ["2 classes ont cette salle : à des heures différentes, ou à corriger."]
    );
    executer(&pool, "ALTER TABLE seance DISABLE TRIGGER USER").await;
    executer(
        &pool,
        &format!(
            "UPDATE seance SET heure_debut = '08:30', heure_fin = '09:30' WHERE id = '{}'",
            p.maths_b.0
        ),
    )
    .await;
    executer(&pool, "ALTER TABLE seance ENABLE TRIGGER USER").await;
    let e = voir(&pool, &m).await;
    assert_eq!(
        la(&e, "Cour").a_savoir,
        ["CM2 A et CM2 B y ont cours en même temps dans l'emploi du temps."]
    );
    changer_salle(&pool, &m.ctx, id, la(&e, "Cour").version, &cour)
        .await
        .map(|e| assert!(la(&e, "Cour").a_savoir.is_empty()))
        .expect("partageable");
}

/// En même temps : une écriture ouverte attend, puis l'autre voit ce qu'elle a fait.
#[sqlx::test(migrations = false)]
async fn en_meme_temps(pool: PgPool) {
    let m = preparer(&pool).await;
    let e = ajouter_salles(&pool, &m.ctx, &["A", "B"].map(salle))
        .await
        .expect("salles");
    let (a, b) = (la(&e, "A"), la(&e, "B").salle);
    let attendre = || tokio::time::sleep(std::time::Duration::from_millis(250));

    // Une classe prend la salle pendant qu'on la retire.
    let mut tx = pool.begin().await.expect("tx");
    sqlx::query("UPDATE classe SET salle_id = $1 WHERE id = $2")
        .bind(a.salle.0)
        .bind(m.cm2a.0)
        .execute(&mut *tx)
        .await
        .expect("classe");
    let (r, ()) = tokio::join!(retirer_salle(&pool, &m.ctx, a.salle, a.version), async {
        attendre().await;
        tx.commit().await.expect("commit");
    });
    assert_eq!(code(r), "SALLE_UTILISEE");

    // On la retire pendant qu'une classe la prend.
    let mut tx = pool.begin().await.expect("tx");
    sqlx::query("UPDATE salle SET deleted_at = now() WHERE id = $1")
        .bind(b.0)
        .execute(&mut *tx)
        .await
        .expect("salle");
    let d = DemandeClasse {
        niveau: "CM2".into(),
        serie: None,
        nom: "CM2 C".into(),
        salle: Some(b),
        titulaire: None,
    };
    let (r, ()) = tokio::join!(creer_classe(&pool, &m.ctx, m.annee, &d), async {
        attendre().await;
        tx.commit().await.expect("commit");
    });
    assert_eq!(code(r), "SALLE_RETIREE");

    // La même salle ajoutée par deux postes : une seule, et le second sait laquelle.
    let nouvelle = [salle("D")];
    let (x, y) = tokio::join!(
        ajouter_salles(&pool, &m.ctx, &nouvelle),
        ajouter_salles(&pool, &m.ctx, &nouvelle)
    );
    assert_eq!(usize::from(x.is_ok()) + usize::from(y.is_ok()), 1);
    assert_eq!(code(x.and(y)), "SALLE_NOM_DEJA_UTILISE");

    // Un programme naît pendant qu'on retire son cycle.
    ajouter_cycle(&pool, &m.ctx, "LYCEE").await.expect("lycée");
    let mut tx = pool.begin().await.expect("tx");
    sqlx::query(
        "INSERT INTO programme (id, ecole_id, annee_scolaire_id, cycle_id, niveau_id, matiere_id,
                                coefficient, heures_semaine)
         SELECT gen_random_uuid(), p.ecole_id, p.annee_scolaire_id, n.cycle_id, n.id, p.matiere_id, 4, 4
           FROM (SELECT * FROM programme LIMIT 1) p, niveau n WHERE n.code = 'TERMINALE'",
    )
    .execute(&mut *tx)
    .await
    .expect("programme");
    let (r, ()) = tokio::join!(retirer_cycle(&pool, &m.ctx, "LYCEE"), async {
        attendre().await;
        tx.rollback().await.expect("annulé");
    });
    r.expect("le programme n'est pas né : retiré");
    ajouter_cycle(&pool, &m.ctx, "LYCEE").await.expect("repris");
    let mut tx = pool.begin().await.expect("tx");
    sqlx::query(
        "INSERT INTO programme (id, ecole_id, annee_scolaire_id, cycle_id, niveau_id, matiere_id,
                                coefficient, heures_semaine)
         SELECT gen_random_uuid(), p.ecole_id, p.annee_scolaire_id, n.cycle_id, n.id, p.matiere_id, 4, 4
           FROM (SELECT * FROM programme LIMIT 1) p, niveau n WHERE n.code = 'TERMINALE'",
    )
    .execute(&mut *tx)
    .await
    .expect("programme");
    let (r, ()) = tokio::join!(retirer_cycle(&pool, &m.ctx, "LYCEE"), async {
        attendre().await;
        tx.commit().await.expect("commit");
    });
    assert_eq!(code(r), "CYCLE_UTILISE");

    // On retire un cycle pendant qu'un programme y naît.
    ajouter_cycle(&pool, &m.ctx, "PRESCOLAIRE")
        .await
        .expect("préscolaire");
    let niveau: String = sqlx::query_scalar(
        "SELECT n.code FROM niveau n JOIN cycle c ON c.id = n.cycle_id
          WHERE c.code = 'PRESCOLAIRE' ORDER BY n.ordre LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .expect("niveau");
    let mut tx = pool.begin().await.expect("tx");
    sqlx::query(
        "UPDATE ecole_cycle SET deleted_at = now()
          WHERE cycle_id = (SELECT id FROM cycle WHERE code = 'PRESCOLAIRE')",
    )
    .execute(&mut *tx)
    .await
    .expect("retrait");
    let d = DemandeProgramme {
        niveau,
        ..lycee("MATH")
    };
    let (r, ()) = tokio::join!(poser_programme(&pool, &m.ctx, m.annee, &d), async {
        attendre().await;
        tx.commit().await.expect("commit");
    });
    assert_eq!(code(r), "CYCLE_RETIRE");
}

/// Les écritures notent leur auteur, et l'ancien service d'une salle passe par le même chemin.
#[sqlx::test(migrations = false)]
async fn auteurs(pool: PgPool) {
    let m = preparer(&pool).await;
    let s = structure::creer_salle(&pool, &m.ctx, &salle("Salle 1"))
        .await
        .expect("salle");
    structure::retirer_salle(&pool, &m.ctx, s, 1)
        .await
        .expect("retirer");
    let e = voir(&pool, &m).await;
    let d = DemandeEcole {
        nom: "Kaloum".into(),
        statut: StatutJuridique::Public,
        enseignement: TypeEnseignement::General,
    };
    corriger(&pool, &m.ctx, &d, e.version)
        .await
        .expect("corriger");
    assert_eq!(
        compter(
            &pool,
            &format!(
                "SELECT (SELECT count(*) FROM salle WHERE deleted_at IS NOT NULL AND modifie_par = '{0}' AND appareil_id = '{1}')
                      + (SELECT count(*) FROM ecole WHERE modifie_par = '{0}' AND appareil_id = '{1}')",
                m.ctx.utilisateur_id.0, m.ctx.appareil_id.0
            )
        )
        .await,
        2
    );
}
