//! Tranche T1 scolarité : élèves, matricules, inscriptions, départs, tuteurs, tutelles.

mod commun;

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use coeur::Erreur;
use coeur::Famille;
use coeur::annee::calendrier::{DemandeCalendrier, ouvrir_calendrier};
use coeur::annee::classes::{DemandeClasse, creer_classe};
use coeur::annee::{DemandeAnnee, cloturer_annee, demarrer_annee, ouvrir_annee};
use coeur::contexte::Contexte;
use coeur::etablissement::structure::ajouter_cycles;
use coeur::scolarite::eleves::{
    DemandeInscription, EleveAInscrire, EtatCivil, Inscrit, inscrire, modifier_eleve, quitter,
};
use coeur::scolarite::lecture::{self, Filtre};
use coeur::scolarite::tuteurs::{
    DemandeTutelle, FicheTuteur, creer_tuteur, designer_contact_principal, detacher_tuteur,
    modifier_tuteur, rattacher_tuteur, regler_acces_portail,
};
use commun::{compter, decider_d_office, executer, installer, membre, refus};
use domaine::enums::{LienTutelle, Sexe, StatutInscription};
use domaine::id::{AnneeScolaireId, ClasseId, EleveId, InscriptionId, TuteurId};
use sqlx::PgPool;
use time::Date;
use time::macros::date;

fn code<T: std::fmt::Debug>(r: Result<T, Erreur>) -> String {
    r.expect_err("refus attendu").code().to_owned()
}

const DEBUT: Date = date!(2026 - 10 - 01);
const FIN: Date = date!(2027 - 06 - 30);

async fn ouvrir(
    pool: &PgPool,
    ctx: &Contexte,
    annee: &str,
    debut: Date,
    fin: Date,
) -> AnneeScolaireId {
    let a = ouvrir_annee(
        pool,
        ctx,
        &DemandeAnnee {
            annee: annee.into(),
            date_debut: debut,
            date_fin: fin,
        },
    )
    .await
    .expect("ouvrir l'année")
    .id;
    for (cycle, decoupage) in [("PRIMAIRE", "TRIMESTRIEL"), ("LYCEE", "SEMESTRIEL")] {
        ouvrir_calendrier(
            pool,
            ctx,
            a,
            &DemandeCalendrier {
                cycle: cycle.into(),
                type_periode: decoupage.into(),
                base_notation: None,
                afficher_rang: true,
            },
        )
        .await
        .expect("calendrier");
    }
    a
}

/// Une école (primaire et lycée), l'année 2026-2027 en préparation, ses calendriers.
async fn preparer(pool: &PgPool) -> (Contexte, AnneeScolaireId) {
    let ctx = installer(pool).await;
    ajouter_cycles(pool, &ctx, &["LYCEE".into()])
        .await
        .expect("lycée");
    let annee = ouvrir(pool, &ctx, "2026-2027", DEBUT, FIN).await;
    (ctx, annee)
}

fn etat_civil(nom: &str, prenom: &str, naissance: Option<Date>) -> EtatCivil {
    EtatCivil {
        nom: nom.into(),
        prenom: prenom.into(),
        sexe: Sexe::Feminin,
        date_naissance: naissance,
        lieu_naissance: Some("Conakry".into()),
        nom_pere: None,
        nom_mere: None,
    }
}

fn demande(
    annee: AnneeScolaireId,
    eleve: EleveAInscrire,
    niveau: &str,
    serie: Option<&str>,
) -> DemandeInscription {
    DemandeInscription {
        annee,
        eleve,
        niveau: niveau.into(),
        serie: serie.map(str::to_owned),
        date_entree: None,
        redoublant: false,
    }
}

async fn nouvel_eleve(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    nom: &str,
    prenom: &str,
) -> Inscrit {
    inscrire(
        pool,
        ctx,
        &demande(
            annee,
            EleveAInscrire::Nouveau(etat_civil(nom, prenom, Some(date!(2015 - 03 - 02)))),
            "CM2",
            None,
        ),
    )
    .await
    .expect("inscrire")
}

async fn version(pool: &PgPool, table: &str, id: uuid::Uuid) -> i64 {
    compter(
        pool,
        &format!("SELECT version FROM {table} WHERE id = '{id}'"),
    )
    .await
}

async fn classe(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    niveau: &str,
    serie: Option<&str>,
    nom: &str,
) -> ClasseId {
    creer_classe(
        pool,
        ctx,
        annee,
        &DemandeClasse {
            niveau: niveau.into(),
            serie: serie.map(str::to_owned),
            nom: nom.into(),
            salle: None,
            titulaire: None,
        },
    )
    .await
    .expect("classe")
}

/// Placement direct en base, en attendant le service de répartition (S2).
async fn placer_sql(
    pool: &PgPool,
    inscription: InscriptionId,
    classe: ClasseId,
    suffixe: Option<i16>,
) {
    let s = suffixe.map_or("NULL".to_owned(), |s| s.to_string());
    executer(
        pool,
        &format!(
            "UPDATE inscription SET classe_id = '{classe}', reparti_le = clock_timestamp(),
                                    suffixe_homonyme = {s} WHERE id = '{}'",
            inscription.0
        ),
    )
    .await;
}

async fn tuteur(pool: &PgPool, ctx: &Contexte, nom: &str, telephone: Option<&str>) -> TuteurId {
    creer_tuteur(
        pool,
        ctx,
        &FicheTuteur {
            nom: nom.into(),
            prenom: "Mariama".into(),
            telephone: telephone.map(str::to_owned),
            profession: None,
        },
    )
    .await
    .expect("tuteur")
}

fn tutelle(inscription: InscriptionId, tuteur: TuteurId, principal: bool) -> DemandeTutelle {
    DemandeTutelle {
        inscription,
        tuteur,
        lien: LienTutelle::Mere,
        contact_principal: principal,
        acces_portail: None,
    }
}

// --- Inscrire ----------------------------------------------------------------------------

#[sqlx::test(migrations = false)]
async fn inscrire_un_nouvel_eleve(pool: PgPool) {
    let (ctx, annee) = preparer(&pool).await;
    let a = nouvel_eleve(&pool, &ctx, annee, "Diallo", "Aïssatou").await;
    assert_eq!(a.matricule, "2026-0001");
    assert!(a.avertissements.is_empty());
    assert_eq!(a.tutelles_reconduites, 0);
    let b = inscrire(
        &pool,
        &ctx,
        &demande(
            annee,
            EleveAInscrire::Nouveau(etat_civil("Bah", "Fanta", None)),
            "CM2",
            None,
        ),
    )
    .await
    .expect("sans date de naissance");
    assert_eq!(b.matricule, "2026-0002");
    assert_eq!(b.avertissements.len(), 1);
    assert_eq!(b.avertissements[0].code, "DATE_NAISSANCE_MANQUANTE");

    // Sans classe, entrée au début de l'année, auteur et appareil écrits, clé de recherche.
    let ligne = sqlx::query!(
        "SELECT i.classe_id, i.date_entree, i.statut, i.modifie_par, i.appareil_id, e.nom_recherche,
                e.modifie_par AS auteur_eleve
           FROM inscription i JOIN eleve e ON e.id = i.eleve_id WHERE i.id = $1",
        a.inscription.0
    )
    .fetch_one(&pool)
    .await
    .expect("lire");
    assert_eq!(ligne.classe_id, None);
    assert_eq!(ligne.date_entree, DEBUT);
    assert_eq!(ligne.statut, "inscrit");
    assert_eq!(ligne.modifie_par, Some(ctx.utilisateur_id.0));
    assert_eq!(ligne.auteur_eleve, Some(ctx.utilisateur_id.0));
    assert_eq!(ligne.appareil_id, Some(ctx.appareil_id.0));
    assert_eq!(ligne.nom_recherche, "diallo aissatou");

    // Refus : rien n'est écrit.
    let nouveau = |n: &str, p: &str, d| EleveAInscrire::Nouveau(etat_civil(n, p, d));
    let essais = [
        (
            demande(annee, nouveau(" ", "Fanta", None), "CM2", None),
            "CHAMP_OBLIGATOIRE",
        ),
        (
            demande(
                annee,
                nouveau("Bah", "Fanta", Some(date!(2030 - 01 - 01))),
                "CM2",
                None,
            ),
            "DATE_NAISSANCE_FUTURE",
        ),
        (
            demande(
                annee,
                nouveau("Bah", "Fanta", Some(date!(1949 - 05 - 01))),
                "CM2",
                None,
            ),
            "DATE_NAISSANCE_INVALIDE",
        ),
        (
            demande(annee, nouveau("Bah", "Fanta", None), "XX", None),
            "NIVEAU_INCONNU",
        ),
        (
            demande(annee, nouveau("Bah", "Fanta", None), "8E", None),
            "CYCLE_NON_PROPOSE",
        ),
        (
            demande(annee, nouveau("Bah", "Fanta", None), "11E", None),
            "SERIE_REQUISE",
        ),
        (
            demande(annee, nouveau("Bah", "Fanta", None), "11E", Some("ZZ")),
            "SERIE_HORS_NIVEAU",
        ),
        (
            demande(annee, nouveau("Bah", "Fanta", None), "CM2", Some("SM")),
            "NIVEAU_SANS_SERIE",
        ),
        (
            DemandeInscription {
                date_entree: Some(date!(2027 - 07 - 01)),
                ..demande(annee, nouveau("Bah", "Fanta", None), "CM2", None)
            },
            "DATE_HORS_ANNEE",
        ),
        (
            demande(
                annee,
                EleveAInscrire::Connu(EleveId::nouveau()),
                "CM2",
                None,
            ),
            "ELEVE_INCONNU",
        ),
        (
            demande(annee, EleveAInscrire::Connu(a.eleve), "CM2", None),
            "ELEVE_DEJA_INSCRIT",
        ),
    ];
    for (d, attendu) in &essais {
        assert_eq!(code(inscrire(&pool, &ctx, d).await), *attendu, "{d:?}");
    }
    assert_eq!(compter(&pool, "SELECT count(*) FROM eleve").await, 2);
    assert_eq!(compter(&pool, "SELECT count(*) FROM inscription").await, 2);
    assert_eq!(
        compter(&pool, "SELECT count(*) FROM matricule_ecole").await,
        2
    );
    let erreur = inscrire(&pool, &ctx, &essais[1].0)
        .await
        .expect_err("refus");
    assert_eq!(erreur.famille(), Famille::Validation);

    // Au lycée, la série est enregistrée.
    let l = inscrire(
        &pool,
        &ctx,
        &demande(
            annee,
            nouveau("Camara", "Ibrahima", None),
            "11E",
            Some("SM"),
        ),
    )
    .await
    .expect("lycée");
    assert_eq!(l.matricule, "2026-0003");
}

#[sqlx::test(migrations = false)]
async fn reinscrire_garde_le_matricule_et_les_tuteurs(pool: PgPool) {
    let (ctx, annee) = preparer(&pool).await;
    let a = nouvel_eleve(&pool, &ctx, annee, "Diallo", "Aïssatou").await;
    let mere = tuteur(&pool, &ctx, "Diallo", Some("622 11 22 33")).await;
    let oncle = tuteur(&pool, &ctx, "Barry", None).await;
    rattacher_tuteur(&pool, &ctx, &tutelle(a.inscription, mere, true))
        .await
        .expect("mère");
    rattacher_tuteur(
        &pool,
        &ctx,
        &DemandeTutelle {
            lien: LienTutelle::Oncle,
            ..tutelle(a.inscription, oncle, false)
        },
    )
    .await
    .expect("oncle");

    // L'année suivante (ouverte pendant que 2026-2027 est en cours, D90).
    let suivante = ouvrir(
        &pool,
        &ctx,
        "2027-2028",
        date!(2027 - 10 - 01),
        date!(2028 - 06 - 30),
    )
    .await;
    let r = inscrire(
        &pool,
        &ctx,
        &demande(suivante, EleveAInscrire::Connu(a.eleve), "CM2", None),
    )
    .await
    .expect("réinscrire");
    assert_eq!(r.eleve, a.eleve);
    assert_eq!(r.matricule, "2026-0001");
    assert_eq!(r.tutelles_reconduites, 2);
    let t = lecture::tutelles(&pool, &ctx, r.inscription)
        .await
        .expect("tutelles");
    assert_eq!(t.len(), 2);
    assert!(t[0].contact_principal && t[0].acces_portail && t[0].tuteur == mere);
    assert!(!t[1].contact_principal && !t[1].acces_portail && t[1].lien == LienTutelle::Oncle);
    // Un nouvel élève de 2027 prend le compteur de 2027.
    let n = nouvel_eleve(&pool, &ctx, suivante, "Sow", "Kadiatou").await;
    assert_eq!(n.matricule, "2027-0001");

    // Après un départ, on réinscrit la même année (D22) : même matricule, même élève.
    quitter(
        &pool,
        &ctx,
        a.inscription,
        StatutInscription::Abandon,
        Some(date!(2027 - 01 - 10)),
    )
    .await
    .expect("abandon");
    let retour = inscrire(
        &pool,
        &ctx,
        &DemandeInscription {
            date_entree: Some(date!(2027 - 02 - 01)),
            ..demande(annee, EleveAInscrire::Connu(a.eleve), "CM2", None)
        },
    )
    .await
    .expect("retour");
    assert_eq!(retour.matricule, "2026-0001");
    assert_eq!(
        compter(&pool, "SELECT count(*) FROM matricule_ecole").await,
        2
    );
}

#[sqlx::test(migrations = false)]
async fn modifier_la_fiche(pool: PgPool) {
    let (ctx, annee) = preparer(&pool).await;
    let a = nouvel_eleve(&pool, &ctx, annee, "Diallo", "Aissatou").await;
    let v = version(&pool, "eleve", a.eleve.0).await;
    let (v2, avert) = modifier_eleve(
        &pool,
        &ctx,
        a.eleve,
        v,
        &etat_civil("Diallo", "Aïssatou Binta", None),
    )
    .await
    .expect("modifier");
    assert_eq!(v2, v + 1);
    assert_eq!(avert.map(|a| a.code), Some("DATE_NAISSANCE_MANQUANTE"));
    assert_eq!(
        code(modifier_eleve(&pool, &ctx, a.eleve, v, &etat_civil("Diallo", "A", None)).await),
        "MODIFIEE_ENTRE_TEMPS"
    );
    assert_eq!(
        code(
            modifier_eleve(
                &pool,
                &ctx,
                EleveId::nouveau(),
                1,
                &etat_civil("Diallo", "A", None)
            )
            .await
        ),
        "ELEVE_INCONNU"
    );
    let nom: String =
        sqlx::query_scalar!("SELECT nom_recherche FROM eleve WHERE id = $1", a.eleve.0)
            .fetch_one(&pool)
            .await
            .expect("lire");
    assert_eq!(nom, "diallo aissatou binta");
}

// --- Départs -----------------------------------------------------------------------------

#[sqlx::test(migrations = false)]
async fn quitter_l_ecole(pool: PgPool) {
    let (ctx, annee) = preparer(&pool).await;
    let a = nouvel_eleve(&pool, &ctx, annee, "Diallo", "Aïssatou").await;
    let v = version(&pool, "inscription", a.inscription.0).await;
    let partir = |motif, date| quitter(&pool, &ctx, a.inscription, motif, date);
    assert_eq!(
        code(partir(StatutInscription::Exclu, None).await),
        "DATE_SORTIE_MANQUANTE"
    );
    assert_eq!(
        code(partir(StatutInscription::Inscrit, Some(date!(2027 - 01 - 10))).await),
        "STATUT_INVALIDE"
    );
    assert_eq!(
        code(partir(StatutInscription::Transfere, Some(date!(2027 - 08 - 10))).await),
        "DATE_HORS_ANNEE"
    );
    let v2 = partir(StatutInscription::Transfere, Some(date!(2027 - 01 - 10)))
        .await
        .expect("transfert");
    assert_eq!(v2, v + 1);
    assert_eq!(
        code(
            quitter(
                &pool,
                &ctx,
                a.inscription,
                StatutInscription::Abandon,
                Some(date!(2027 - 01 - 11))
            )
            .await
        ),
        "INSCRIPTION_CLOSE"
    );
    assert_eq!(
        code(
            quitter(
                &pool,
                &ctx,
                InscriptionId::nouveau(),
                StatutInscription::Abandon,
                Some(date!(2027 - 01 - 11))
            )
            .await
        ),
        "INTROUVABLE"
    );
    let l = sqlx::query!(
        "SELECT statut, date_sortie FROM inscription WHERE id = $1",
        a.inscription.0
    )
    .fetch_one(&pool)
    .await
    .expect("lire");
    assert_eq!(
        (l.statut.as_str(), l.date_sortie),
        ("transfere", Some(date!(2027 - 01 - 10)))
    );
}

#[sqlx::test(migrations = false)]
async fn un_depart_renumerote_les_homonymes(pool: PgPool) {
    let (ctx, annee) = preparer(&pool).await;
    let c = classe(&pool, &ctx, annee, "CM2", None, "CM2 A").await;
    let a = nouvel_eleve(&pool, &ctx, annee, "Bah", "Mamadou").await;
    let b = nouvel_eleve(&pool, &ctx, annee, "BAH", "Mamadou").await;
    let d = nouvel_eleve(&pool, &ctx, annee, "Camara", "Fodé").await;
    placer_sql(&pool, a.inscription, c, Some(1)).await;
    placer_sql(&pool, b.inscription, c, Some(2)).await;
    placer_sql(&pool, d.inscription, c, None).await;
    quitter(
        &pool,
        &ctx,
        a.inscription,
        StatutInscription::Abandon,
        Some(date!(2027 - 01 - 10)),
    )
    .await
    .expect("départ");
    let liste = lecture::inscriptions(&pool, &ctx, annee, Filtre::Classe(c))
        .await
        .expect("liste");
    let suffixe = |i: InscriptionId| {
        liste
            .iter()
            .find(|l| l.id == i)
            .expect("présent")
            .suffixe_homonyme
    };
    // Le seul Mamadou Bah restant n'a plus de numéro ; le parti garde le sien (historique).
    assert_eq!(suffixe(b.inscription), None);
    assert_eq!(suffixe(a.inscription), Some(1));
    assert_eq!(suffixe(d.inscription), None);
    // Le départ garde la classe (D22).
    assert!(liste.iter().all(|l| l.classe == Some(c)));
}

// --- Tuteurs et tutelles -----------------------------------------------------------------

#[sqlx::test(migrations = false)]
async fn tuteurs_et_tutelles(pool: PgPool) {
    let (ctx, annee) = preparer(&pool).await;
    let a = nouvel_eleve(&pool, &ctx, annee, "Diallo", "Aïssatou").await;
    let mere = tuteur(&pool, &ctx, "Diallo", Some("+224 622 11 22 33")).await;
    let pere = tuteur(&pool, &ctx, "Diallo", None).await;
    assert_eq!(
        code(
            creer_tuteur(
                &pool,
                &ctx,
                &FicheTuteur {
                    nom: "Bah".into(),
                    prenom: "Ousmane".into(),
                    telephone: Some("12345".into()),
                    profession: None,
                },
            )
            .await
        ),
        "FORMAT_INVALIDE"
    );
    let v = version(&pool, "tuteur", mere.0).await;
    let fiche = FicheTuteur {
        nom: "Diallo".into(),
        prenom: "Mariama".into(),
        telephone: Some("622112233".into()),
        profession: Some("Commerçante".into()),
    };
    assert_eq!(
        modifier_tuteur(&pool, &ctx, mere, v, &fiche)
            .await
            .expect("modifier"),
        v + 1
    );
    assert_eq!(
        code(modifier_tuteur(&pool, &ctx, mere, v, &fiche).await),
        "MODIFIEE_ENTRE_TEMPS"
    );
    assert_eq!(
        code(modifier_tuteur(&pool, &ctx, TuteurId::nouveau(), 1, &fiche).await),
        "INTROUVABLE"
    );

    rattacher_tuteur(&pool, &ctx, &tutelle(a.inscription, mere, true))
        .await
        .expect("mère");
    assert_eq!(
        code(rattacher_tuteur(&pool, &ctx, &tutelle(a.inscription, mere, false)).await),
        "TUTEUR_DEJA_RATTACHE"
    );
    assert_eq!(
        code(rattacher_tuteur(&pool, &ctx, &tutelle(a.inscription, pere, true)).await),
        "CONTACT_PRINCIPAL_DEJA_DESIGNE"
    );
    assert_eq!(
        code(
            rattacher_tuteur(
                &pool,
                &ctx,
                &tutelle(a.inscription, TuteurId::nouveau(), false)
            )
            .await
        ),
        "INTROUVABLE"
    );
    rattacher_tuteur(
        &pool,
        &ctx,
        &DemandeTutelle {
            lien: LienTutelle::Pere,
            acces_portail: Some(true),
            ..tutelle(a.inscription, pere, false)
        },
    )
    .await
    .expect("père");

    designer_contact_principal(&pool, &ctx, a.inscription, pere)
        .await
        .expect("changer");
    regler_acces_portail(&pool, &ctx, a.inscription, mere, false)
        .await
        .expect("fermer");
    let t = lecture::tutelles(&pool, &ctx, a.inscription)
        .await
        .expect("lire");
    assert_eq!(t[0].tuteur, pere);
    assert!(t[0].contact_principal && t[0].acces_portail);
    assert!(!t[1].contact_principal && !t[1].acces_portail);
    assert_eq!(
        code(regler_acces_portail(&pool, &ctx, a.inscription, TuteurId::nouveau(), true).await),
        "TUTELLE_INCONNUE"
    );

    // Un élève placé garde un contact principal (D146).
    let c = classe(&pool, &ctx, annee, "CM2", None, "CM2 A").await;
    placer_sql(&pool, a.inscription, c, None).await;
    assert_eq!(
        code(detacher_tuteur(&pool, &ctx, a.inscription, pere).await),
        "CONTACT_PRINCIPAL_REQUIS"
    );
    detacher_tuteur(&pool, &ctx, a.inscription, mere)
        .await
        .expect("retirer la mère");
    assert_eq!(
        lecture::tutelles(&pool, &ctx, a.inscription)
            .await
            .expect("lire")
            .len(),
        1
    );
    // On peut la rattacher à nouveau.
    rattacher_tuteur(&pool, &ctx, &tutelle(a.inscription, mere, false))
        .await
        .expect("rattacher");

    // Un élève parti ne change plus de tuteurs.
    quitter(
        &pool,
        &ctx,
        a.inscription,
        StatutInscription::Abandon,
        Some(date!(2027 - 01 - 10)),
    )
    .await
    .expect("départ");
    assert_eq!(
        code(designer_contact_principal(&pool, &ctx, a.inscription, mere).await),
        "ELEVE_PARTI"
    );
}

// --- Lectures et droits ------------------------------------------------------------------

#[sqlx::test(migrations = false)]
async fn lectures(pool: PgPool) {
    let (ctx, annee) = preparer(&pool).await;
    let a = nouvel_eleve(&pool, &ctx, annee, "Diallo", "Aïssatou").await;
    let b = nouvel_eleve(&pool, &ctx, annee, "Bah", "Fanta").await;
    let c = classe(&pool, &ctx, annee, "CM2", None, "CM2 A").await;
    placer_sql(&pool, b.inscription, c, None).await;

    let toutes = lecture::inscriptions(&pool, &ctx, annee, Filtre::Toutes)
        .await
        .expect("toutes");
    assert_eq!(
        toutes.iter().map(|i| i.nom.as_str()).collect::<Vec<_>>(),
        ["Bah", "Diallo"]
    );
    assert_eq!(toutes[1].matricule.as_deref(), Some("2026-0001"));
    let non = lecture::inscriptions(&pool, &ctx, annee, Filtre::NonReparties)
        .await
        .expect("non");
    assert_eq!(non.len(), 1);
    assert_eq!(non[0].id, a.inscription);
    let dans = lecture::inscriptions(&pool, &ctx, annee, Filtre::Classe(c))
        .await
        .expect("classe");
    assert_eq!(dans[0].classe_nom.as_deref(), Some("CM2 A"));

    let trouves = lecture::rechercher_eleves(&pool, &ctx, "AISSA")
        .await
        .expect("nom");
    assert_eq!(trouves.len(), 1);
    assert_eq!(trouves[0].derniere_annee, "2026-2027");
    let par_matricule = lecture::rechercher_eleves(&pool, &ctx, "2026-0002")
        .await
        .expect("matricule");
    assert_eq!(par_matricule[0].eleve, b.eleve);
    assert!(
        lecture::rechercher_eleves(&pool, &ctx, "100%")
            .await
            .expect("motif")
            .is_empty()
    );
    assert_eq!(
        code(lecture::rechercher_eleves(&pool, &ctx, " a ").await),
        "RECHERCHE_TROP_COURTE"
    );

    tuteur(&pool, &ctx, "Diallo", Some("622112233")).await;
    tuteur(&pool, &ctx, "Barry", None).await;
    assert_eq!(
        lecture::tuteurs(&pool, &ctx, "").await.expect("tous").len(),
        2
    );
    assert_eq!(
        lecture::tuteurs(&pool, &ctx, "11 22")
            .await
            .expect("téléphone")[0]
            .nom,
        "Diallo"
    );
    assert_eq!(
        lecture::tuteurs(&pool, &ctx, "barry mariama")
            .await
            .expect("nom")
            .len(),
        1
    );
}

#[sqlx::test(migrations = false)]
async fn permissions(pool: PgPool) {
    let (ctx, annee) = preparer(&pool).await;
    let a = nouvel_eleve(&pool, &ctx, annee, "Diallo", "Aïssatou").await;
    let comptable = membre(&pool, &ctx, "622000222", "comptable").await;
    let censeur = membre(&pool, &ctx, "622000333", "censeur").await;
    let secretaire = membre(&pool, &ctx, "622000444", "secretaire").await;
    let d = demande(
        annee,
        EleveAInscrire::Nouveau(etat_civil("Bah", "Fanta", None)),
        "CM2",
        None,
    );
    assert_eq!(code(inscrire(&pool, &comptable, &d).await), "INTERDIT");
    assert_eq!(code(inscrire(&pool, &censeur, &d).await), "INTERDIT");
    assert_eq!(
        code(
            creer_tuteur(
                &pool,
                &censeur,
                &FicheTuteur {
                    nom: "Bah".into(),
                    prenom: "Ousmane".into(),
                    telephone: None,
                    profession: None,
                }
            )
            .await
        ),
        "INTERDIT"
    );
    assert_eq!(
        code(lecture::inscriptions(&pool, &comptable, annee, Filtre::Toutes).await),
        "INTERDIT"
    );
    assert_eq!(
        code(lecture::tuteurs(&pool, &comptable, "").await),
        "INTERDIT"
    );
    // Le censeur répartit : il lit les listes.
    assert_eq!(
        lecture::inscriptions(&pool, &censeur, annee, Filtre::Toutes)
            .await
            .expect("censeur")
            .len(),
        1
    );
    inscrire(&pool, &secretaire, &d).await.expect("secrétariat");
    assert_eq!(
        code(
            quitter(
                &pool,
                &comptable,
                a.inscription,
                StatutInscription::Abandon,
                Some(date!(2027 - 01 - 10))
            )
            .await
        ),
        "INTERDIT"
    );
    assert_eq!(compter(&pool, "SELECT count(*) FROM eleve").await, 2);
}

// --- Clôture -----------------------------------------------------------------------------

#[sqlx::test(migrations = false)]
async fn cloture_exige_la_repartition(pool: PgPool) {
    let (ctx, annee) = preparer(&pool).await;
    let a = nouvel_eleve(&pool, &ctx, annee, "Diallo", "Aïssatou").await;
    let b = nouvel_eleve(&pool, &ctx, annee, "Bah", "Fanta").await;
    let v = version(&pool, "annee_scolaire", annee.0).await;
    let v = demarrer_annee(&pool, &ctx, annee, v)
        .await
        .expect("démarrer");
    let e = cloturer_annee(&pool, &ctx, annee, v)
        .await
        .expect_err("refus");
    assert_eq!(e.code(), "INSCRIPTIONS_NON_REPARTIES");
    assert!(e.to_string().starts_with("2 élève(s)"), "{e}");
    // Un élève parti sans classe ne bloque pas la clôture.
    quitter(
        &pool,
        &ctx,
        b.inscription,
        StatutInscription::Abandon,
        Some(date!(2026 - 12 - 01)),
    )
    .await
    .expect("abandon");
    let c = classe(&pool, &ctx, annee, "CM2", None, "CM2 A").await;
    placer_sql(&pool, a.inscription, c, None).await;
    // Toute la classe a sa décision (E3).
    assert_eq!(
        code(cloturer_annee(&pool, &ctx, annee, v).await),
        "DECISIONS_MANQUANTES"
    );
    decider_d_office(&pool).await;
    cloturer_annee(&pool, &ctx, annee, v)
        .await
        .expect("clôturer");
    assert_eq!(
        code(
            inscrire(
                &pool,
                &ctx,
                &demande(annee, EleveAInscrire::Connu(a.eleve), "CM2", None)
            )
            .await
        ),
        "ANNEE_CLOTUREE"
    );
    let mere = tuteur(&pool, &ctx, "Diallo", None).await;
    assert_eq!(
        code(rattacher_tuteur(&pool, &ctx, &tutelle(a.inscription, mere, true)).await),
        "ANNEE_CLOTUREE"
    );
}

// --- Contraintes de la base --------------------------------------------------------------

#[sqlx::test(migrations = false)]
async fn la_base_refuse(pool: PgPool) {
    let (ctx, annee) = preparer(&pool).await;
    let a = nouvel_eleve(&pool, &ctx, annee, "Diallo", "Aïssatou").await;
    let lycee = inscrire(
        &pool,
        &ctx,
        &demande(
            annee,
            EleveAInscrire::Nouveau(etat_civil("Sow", "Awa", None)),
            "11E",
            Some("SM"),
        ),
    )
    .await
    .expect("lycée");
    let se = classe(&pool, &ctx, annee, "11E", Some("SE"), "11E SE").await;
    let cm2 = classe(&pool, &ctx, annee, "CM2", None, "CM2 A").await;
    let cm1 = classe(&pool, &ctx, annee, "CM1", None, "CM1 A").await;
    let i = a.inscription.0;
    let copie = format!(
        "INSERT INTO inscription (id, ecole_id, annee_scolaire_id, annee_id, eleve_id, cycle_id, niveau_id, date_entree)
         SELECT gen_random_uuid(), ecole_id, annee_scolaire_id, annee_id, eleve_id, cycle_id, niveau_id, date_entree
           FROM inscription WHERE id = '{i}'"
    );
    let cas = [
        (copie.clone(), "ELEVE_DEJA_INSCRIT"),
        (
            format!("UPDATE inscription SET statut = 'abandon' WHERE id = '{i}'"),
            "DATE_SORTIE_MANQUANTE",
        ),
        (
            format!("UPDATE inscription SET date_sortie = '2027-01-01' WHERE id = '{i}'"),
            "DATE_SORTIE_MANQUANTE",
        ),
        (
            format!("UPDATE inscription SET date_entree = '2027-07-01' WHERE id = '{i}'"),
            "DATE_HORS_ANNEE",
        ),
        (
            format!(
                "UPDATE inscription SET date_entree = '2026-11-02', statut = 'abandon', date_sortie = '2026-10-15' WHERE id = '{i}'"
            ),
            "SORTIE_AVANT_ENTREE",
        ),
        (
            format!("UPDATE inscription SET classe_id = '{cm2}' WHERE id = '{i}'"),
            "INTEGRITE",
        ),
        (
            format!("UPDATE inscription SET suffixe_homonyme = 1 WHERE id = '{i}'"),
            "INTEGRITE",
        ),
        (
            format!(
                "UPDATE inscription SET classe_id = '{se}', reparti_le = now() WHERE id = '{}'",
                lycee.inscription.0
            ),
            "CLASSE_AUTRE_SERIE",
        ),
        (
            format!(
                "UPDATE inscription SET classe_id = '{cm1}', reparti_le = now() WHERE id = '{i}'"
            ),
            "INTEGRITE",
        ),
        (
            format!(
                "UPDATE inscription SET serie_id = NULL WHERE id = '{}'",
                lycee.inscription.0
            ),
            "SERIE_REQUISE",
        ),
        (
            format!(
                "UPDATE eleve SET date_naissance = '1950-01-01' WHERE id = '{}'",
                a.eleve.0
            ),
            "DATE_NAISSANCE_INVALIDE",
        ),
        (
            format!("UPDATE eleve SET sexe = 'X' WHERE id = '{}'", a.eleve.0),
            "VALEUR_NON_AUTORISEE",
        ),
        (
            format!(
                "UPDATE matricule_ecole SET matricule = '2026-0002' WHERE eleve_id = '{}'",
                a.eleve.0
            ),
            "MATRICULE_DEJA_UTILISE",
        ),
    ];
    for (sql, attendu) in &cas {
        assert_eq!(refus(&pool, sql).await.code(), *attendu, "{sql}");
    }

    // Une classe qui a des élèves ne change pas de série ; l'année ne laisse pas d'inscription dehors.
    let sm = classe(&pool, &ctx, annee, "11E", Some("SM"), "11E SM").await;
    placer_sql(&pool, lycee.inscription, sm, None).await;
    assert_eq!(
        refus(&pool, &format!("UPDATE classe SET serie_id = (SELECT serie_id FROM classe WHERE id = '{se}') WHERE id = '{sm}'")).await.code(),
        "CLASSE_NON_VIDE"
    );
    assert_eq!(
        refus(
            &pool,
            &format!(
                "UPDATE annee_scolaire SET date_debut = '2026-10-15' WHERE id = '{}'",
                annee.0
            )
        )
        .await
        .code(),
        "INSCRIPTION_HORS_ANNEE"
    );

    // Deux contacts principaux.
    let t1 = tuteur(&pool, &ctx, "Diallo", None).await;
    let t2 = tuteur(&pool, &ctx, "Barry", None).await;
    rattacher_tuteur(&pool, &ctx, &tutelle(a.inscription, t1, true))
        .await
        .expect("t1");
    rattacher_tuteur(&pool, &ctx, &tutelle(a.inscription, t2, false))
        .await
        .expect("t2");
    assert_eq!(
        refus(
            &pool,
            &format!("UPDATE tutelle SET contact_principal = true WHERE tuteur_id = '{t2}'")
        )
        .await
        .code(),
        "CONTACT_PRINCIPAL_DEJA_DESIGNE"
    );
}

// --- Concurrence -------------------------------------------------------------------------

/// Deux secrétariats inscrivent en même temps : deux matricules différents, jamais d'échec.
#[sqlx::test(migrations = false)]
async fn deux_inscriptions_simultanees_ont_deux_matricules(pool: PgPool) {
    let (ctx, annee) = preparer(&pool).await;
    for tour in 0..5 {
        let d1 = demande(
            annee,
            EleveAInscrire::Nouveau(etat_civil("Bah", "Fanta", None)),
            "CM2",
            None,
        );
        let d2 = demande(
            annee,
            EleveAInscrire::Nouveau(etat_civil("Sow", "Awa", None)),
            "CM2",
            None,
        );
        let (a, b) = tokio::join!(inscrire(&pool, &ctx, &d1), inscrire(&pool, &ctx, &d2));
        let (a, b) = (a.expect("première"), b.expect("seconde"));
        assert_ne!(a.matricule, b.matricule, "tour {tour}");
    }
    assert_eq!(
        compter(
            &pool,
            "SELECT count(DISTINCT matricule) FROM matricule_ecole"
        )
        .await,
        10
    );
    assert_eq!(
        compter(&pool, "SELECT dernier_numero::int8 FROM compteur_matricule").await,
        10
    );
}

/// Le même élève réinscrit deux fois en même temps : une seule inscription.
#[sqlx::test(migrations = false)]
async fn une_seule_reinscription_simultanee(pool: PgPool) {
    let (ctx, annee) = preparer(&pool).await;
    let suivante = ouvrir(
        &pool,
        &ctx,
        "2027-2028",
        date!(2027 - 10 - 01),
        date!(2028 - 06 - 30),
    )
    .await;
    for _ in 0..3 {
        let a = nouvel_eleve(&pool, &ctx, annee, "Diallo", "Aïssatou").await;
        let d = demande(suivante, EleveAInscrire::Connu(a.eleve), "CM2", None);
        let (x, y) = tokio::join!(inscrire(&pool, &ctx, &d), inscrire(&pool, &ctx, &d));
        let mut codes: Vec<String> = [x, y]
            .into_iter()
            .map(|r| r.map_or_else(|e| e.code().to_owned(), |_| "OK".into()))
            .collect();
        codes.sort();
        assert_eq!(codes, ["ELEVE_DEJA_INSCRIT", "OK"]);
    }
    assert_eq!(
        compter(
            &pool,
            &format!(
                "SELECT count(*) FROM inscription WHERE annee_scolaire_id = '{}'",
                suivante.0
            )
        )
        .await,
        3
    );
}

/// Deux contacts principaux désignés en même temps : un seul passe.
#[sqlx::test(migrations = false)]
async fn un_seul_contact_principal_a_la_fois(pool: PgPool) {
    let (ctx, annee) = preparer(&pool).await;
    for _ in 0..3 {
        let a = nouvel_eleve(&pool, &ctx, annee, "Diallo", "Aïssatou").await;
        let t1 = tuteur(&pool, &ctx, "Diallo", None).await;
        let t2 = tuteur(&pool, &ctx, "Barry", None).await;
        let (d1, d2) = (
            tutelle(a.inscription, t1, true),
            tutelle(a.inscription, t2, true),
        );
        let (x, y) = tokio::join!(
            rattacher_tuteur(&pool, &ctx, &d1),
            rattacher_tuteur(&pool, &ctx, &d2)
        );
        let mut codes: Vec<String> = [x, y]
            .into_iter()
            .map(|r| r.map_or_else(|e| e.code().to_owned(), |_| "OK".into()))
            .collect();
        codes.sort();
        assert_eq!(codes, ["CONTACT_PRINCIPAL_DEJA_DESIGNE", "OK"]);
    }
}

/// Trois homonymes ; le premier et le dernier partent en même temps. Le recalcul de chaque
/// départ doit voir l'autre : la classe les sérialise. Sans ce verrou, le dernier départ
/// recalcule sur une liste où le premier est encore là, ne change rien, et le premier laisse
/// au seul restant un numéro « 1 » qui ne veut plus rien dire.
#[sqlx::test(migrations = false)]
async fn deux_departs_simultanes_dans_une_classe(pool: PgPool) {
    let (ctx, annee) = preparer(&pool).await;
    for tour in 0..5 {
        let c = classe(&pool, &ctx, annee, "CM2", None, &format!("CM2 {tour}")).await;
        let mut trois = Vec::new();
        for rang in 1..=3 {
            let e = nouvel_eleve(&pool, &ctx, annee, "Bah", "Mamadou").await;
            placer_sql(&pool, e.inscription, c, Some(rang)).await;
            trois.push(e.inscription);
        }
        let sortie = Some(date!(2027 - 01 - 10));
        let (x, y) = tokio::join!(
            quitter(&pool, &ctx, trois[0], StatutInscription::Abandon, sortie),
            quitter(&pool, &ctx, trois[2], StatutInscription::Exclu, sortie)
        );
        x.expect("premier départ");
        y.expect("second départ");
        let restant: Option<i16> = sqlx::query_scalar!(
            "SELECT suffixe_homonyme FROM inscription WHERE id = $1",
            trois[1].0
        )
        .fetch_one(&pool)
        .await
        .expect("lire");
        assert_eq!(restant, None, "tour {tour}");
    }
}

/// Une inscription en cours retient la clôture, qui la compte ensuite comme non répartie.
#[sqlx::test(migrations = false)]
async fn cloture_et_inscription_simultanees(pool: PgPool) {
    let (ctx, annee) = preparer(&pool).await;
    let v = version(&pool, "annee_scolaire", annee.0).await;
    let v = demarrer_annee(&pool, &ctx, annee, v)
        .await
        .expect("démarrer");
    let mut ecriture = pool.begin().await.expect("transaction");
    let a = nouvel_eleve(&pool, &ctx, annee, "Diallo", "Aïssatou").await;
    // Une ligne de plus, écrite dans une transaction encore ouverte.
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "UPDATE inscription SET redoublant = true WHERE id = '{}'",
        a.inscription.0
    )))
    .execute(&mut *ecriture)
    .await
    .expect("écrire");
    let fini = AtomicBool::new(false);
    let (cloture, ()) = tokio::join!(
        async {
            let r = cloturer_annee(&pool, &ctx, annee, v).await;
            fini.store(true, Ordering::SeqCst);
            r
        },
        async {
            tokio::time::sleep(Duration::from_millis(300)).await;
            assert!(
                !fini.load(Ordering::SeqCst),
                "la clôture attend l'écriture en cours"
            );
            ecriture.commit().await.expect("valider");
        }
    );
    assert_eq!(code(cloture), "INSCRIPTIONS_NON_REPARTIES");
}
