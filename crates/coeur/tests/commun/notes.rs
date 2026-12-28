//! Une école primaire prête pour les notes : année, calendrier à deux trimestres, programme
//! de CM2, poids, deux classes, enseignants et trois élèves (tests de T2).

use coeur::Erreur;
use coeur::annee::calendrier::{
    DemandeCalendrier, DemandePeriode, ouvrir_calendrier, poser_periode,
};
use coeur::annee::classes::{DemandeClasse, attribuer, creer_classe};
use coeur::annee::programme::{DemandeProgramme, poser_programme};
use coeur::annee::{DemandeAnnee, demarrer_annee, ouvrir_annee};
use coeur::contexte::Contexte;
use coeur::etablissement::structure::{DemandeEnseignant, creer_enseignant};
use coeur::evaluation::notes::{LigneNote, saisir_notes};
use coeur::evaluation::periodes::cloturer_periode;
use coeur::evaluation::{DemandeEvaluation, DemandePonderation, creer_evaluation, ponderer};
use coeur::scolarite::eleves::{DemandeInscription, EleveAInscrire, EtatCivil, inscrire};
use coeur::scolarite::repartition::placer_plusieurs;
use coeur::scolarite::tuteurs::{DemandeTutelle, FicheTuteur, creer_tuteur, rattacher_tuteur};
use domaine::annee::Centiemes;
use domaine::enums::{LienTutelle, Sexe, StatutNote};
use domaine::id::{
    AnneeScolaireId, AttributionId, CalendrierId, CalendrierPeriodeId, ClasseId, EnseignantId,
    EvaluationId, InscriptionId, UtilisateurId,
};
use sqlx::PgPool;
use time::Date;
use time::macros::date;

use super::{installer, membre};

pub fn code<T: std::fmt::Debug>(r: Result<T, Erreur>) -> String {
    r.expect_err("refus attendu").code().to_owned()
}

pub fn c(n: i64) -> Centiemes {
    Centiemes::depuis_centiemes(n)
}

/// Une école primaire, l'année 2026-2027, deux trimestres, CM2 (maths coefficient 4, français
/// 2), devoir poids 1 et composition poids 2, deux classes de CM2, trois élèves en CM2 A.
/// Les maths de CM2 A sont à un enseignant qui a un compte (`prof`), le français à un autre.
pub struct Monde {
    pub ctx: Contexte,
    pub prof: Contexte,
    pub annee: AnneeScolaireId,
    pub calendrier: CalendrierId,
    pub t1: CalendrierPeriodeId,
    pub t2: CalendrierPeriodeId,
    pub cm2a: ClasseId,
    pub cm2b: ClasseId,
    pub maths: AttributionId,
    pub francais: AttributionId,
    pub fiche_prof: EnseignantId,
    pub eleves: Vec<InscriptionId>,
}

pub async fn enseignant(
    pool: &PgPool,
    ctx: &Contexte,
    nom: &str,
    compte: Option<UtilisateurId>,
) -> EnseignantId {
    creer_enseignant(
        pool,
        ctx,
        &DemandeEnseignant {
            nom: nom.into(),
            prenom: "Fanta".into(),
            matricule: None,
            sexe: None,
            telephone: None,
            compte,
        },
    )
    .await
    .expect("enseignant")
}

pub async fn classe(pool: &PgPool, ctx: &Contexte, annee: AnneeScolaireId, nom: &str) -> ClasseId {
    creer_classe(
        pool,
        ctx,
        annee,
        &DemandeClasse {
            niveau: "CM2".into(),
            serie: None,
            nom: nom.into(),
            salle: None,
            titulaire: None,
        },
    )
    .await
    .expect("classe")
}

pub async fn eleve(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    nom: &str,
    classe: ClasseId,
) -> InscriptionId {
    let i = inscrire(
        pool,
        ctx,
        &DemandeInscription {
            annee,
            eleve: EleveAInscrire::Nouveau(EtatCivil {
                nom: nom.into(),
                prenom: "Aïssatou".into(),
                sexe: Sexe::Feminin,
                date_naissance: Some(date!(2015 - 03 - 02)),
                lieu_naissance: None,
                nom_pere: None,
                nom_mere: None,
            }),
            niveau: "CM2".into(),
            serie: None,
            date_entree: None,
            redoublant: false,
        },
    )
    .await
    .expect("inscrire")
    .inscription;
    let t = creer_tuteur(
        pool,
        ctx,
        &FicheTuteur {
            nom: nom.into(),
            prenom: "Mariama".into(),
            telephone: None,
            profession: None,
        },
    )
    .await
    .expect("tuteur");
    rattacher_tuteur(
        pool,
        ctx,
        &DemandeTutelle {
            inscription: i,
            tuteur: t,
            lien: LienTutelle::Mere,
            contact_principal: true,
            acces_portail: None,
        },
    )
    .await
    .expect("tutelle");
    let b = placer_plusieurs(pool, ctx, &[(i, classe)])
        .await
        .expect("placer");
    assert!(b.refus.is_empty(), "{:?}", b.refus);
    i
}

pub async fn preparer(pool: &PgPool) -> Monde {
    let ctx = installer(pool).await;
    let annee = ouvrir_annee(
        pool,
        &ctx,
        &DemandeAnnee {
            annee: "2026-2027".into(),
            date_debut: date!(2026 - 10 - 01),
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
    let periode = |code: &str, debut: Date, fin: Date| DemandePeriode {
        periode: code.into(),
        date_debut: debut,
        date_fin: fin,
        poids: None,
    };
    let t1 = poser_periode(
        pool,
        &ctx,
        calendrier,
        &periode("T1", date!(2026 - 10 - 01), date!(2026 - 12 - 20)),
    )
    .await
    .expect("T1");
    let t2 = poser_periode(
        pool,
        &ctx,
        calendrier,
        &periode("T2", date!(2027 - 01 - 05), date!(2027 - 03 - 31)),
    )
    .await
    .expect("T2");
    let ligne = |matiere: &str, coefficient: &str| DemandeProgramme {
        niveau: "CM2".into(),
        serie: None,
        matiere: matiere.into(),
        coefficient: coefficient.into(),
        heures_semaine: "4".into(),
        type_salle: None,
    };
    let p_maths = poser_programme(pool, &ctx, annee, &ligne("MATH", "4"))
        .await
        .expect("maths");
    let p_fr = poser_programme(pool, &ctx, annee, &ligne("FR", "2"))
        .await
        .expect("français");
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
    let cm2a = classe(pool, &ctx, annee, "CM2 A").await;
    let cm2b = classe(pool, &ctx, annee, "CM2 B").await;
    let prof = membre(pool, &ctx, "622000555", "enseignant").await;
    let fiche_prof = enseignant(pool, &ctx, "Sylla", Some(prof.utilisateur_id)).await;
    let autre = enseignant(pool, &ctx, "Touré", None).await;
    let maths = attribuer(pool, &ctx, cm2a, p_maths, fiche_prof)
        .await
        .expect("maths");
    let francais = attribuer(pool, &ctx, cm2a, p_fr, autre)
        .await
        .expect("français");
    let mut eleves = Vec::new();
    for nom in ["Bah", "Camara", "Diallo"] {
        eleves.push(eleve(pool, &ctx, annee, nom, cm2a).await);
    }
    Monde {
        ctx,
        prof,
        annee,
        calendrier,
        t1,
        t2,
        cm2a,
        cm2b,
        maths,
        francais,
        fiche_prof,
        eleves,
    }
}

pub fn demande(
    attribution: AttributionId,
    t: &str,
    libelle: &str,
    jour: Date,
    sur: &str,
) -> DemandeEvaluation {
    DemandeEvaluation {
        attribution,
        type_evaluation: t.into(),
        libelle: libelle.into(),
        date: jour,
        note_sur: sur.into(),
        compte_dans_moyenne: true,
    }
}

pub async fn evaluation(
    pool: &PgPool,
    ctx: &Contexte,
    attribution: AttributionId,
    t: &str,
    jour: Date,
) -> EvaluationId {
    creer_evaluation(pool, ctx, &demande(attribution, t, "Contrôle", jour, "20"))
        .await
        .expect("évaluation")
}

pub fn notee(i: InscriptionId, valeur: &str) -> LigneNote {
    LigneNote {
        inscription: i,
        statut: StatutNote::Notee,
        valeur: Some(valeur.into()),
        version: None,
    }
}

pub fn statut(i: InscriptionId, s: StatutNote) -> LigneNote {
    LigneNote {
        inscription: i,
        statut: s,
        valeur: None,
        version: None,
    }
}

pub async fn noter(pool: &PgPool, ctx: &Contexte, e: EvaluationId, lignes: &[LigneNote]) {
    let b = saisir_notes(pool, ctx, e, lignes).await.expect("saisie");
    assert!(b.refus.is_empty(), "{:?}", b.refus);
}

/// La caisse de la petite école (tests de F3, essai du bureau) : scolarité obligatoire de
/// 600 000 en trois fois (octobre, janvier, avril) pour chaque élève ; l'école accepte les
/// espèces et Orange Money (avec numéro de transaction).
pub async fn ouvrir_la_caisse(pool: &PgPool, m: &Monde) {
    use coeur::finances::eleves::rattraper_frais;
    use coeur::finances::{
        DemandeTarif, DemandeTypeFrais, accepter_modes, declarer_type_frais, poser_echeancier,
        poser_tarif,
    };
    use domaine::enums::CategorieFrais;
    use domaine::finances::Echeance;
    declarer_type_frais(
        pool,
        &m.ctx,
        &DemandeTypeFrais {
            code: "SCOLARITE".into(),
            libelle: "Scolarité".into(),
            categorie: CategorieFrais::Scolarite,
            obligatoire: true,
        },
    )
    .await
    .expect("type");
    let t = poser_tarif(
        pool,
        &m.ctx,
        &DemandeTarif {
            annee: m.annee,
            type_frais: "SCOLARITE".into(),
            cycle: None,
            niveau: None,
            montant: 600_000,
        },
    )
    .await
    .expect("tarif");
    let e = |libelle: &str, date_limite: Date| Echeance {
        libelle: libelle.into(),
        date_limite,
        montant: 200_000,
    };
    poser_echeancier(
        pool,
        &m.ctx,
        t.id,
        t.version,
        &[
            e("Octobre", date!(2026 - 10 - 31)),
            e("Janvier", date!(2027 - 01 - 31)),
            e("Avril", date!(2027 - 04 - 30)),
        ],
    )
    .await
    .expect("échéancier");
    rattraper_frais(pool, &m.ctx, m.annee)
        .await
        .expect("rattrapage");
    accepter_modes(pool, &m.ctx, &["ESPECES".into(), "ORANGE_MONEY".into()])
        .await
        .expect("modes");
}

/// Un autre frais obligatoire, d'un seul montant (sans échéancier : dû à la fin de l'année),
/// posé pour chaque élève : la caisse choisit alors quels frais régler (D-062, point 6).
pub async fn ajouter_un_frais(pool: &PgPool, m: &Monde, code: &str, libelle: &str, montant: i64) {
    use coeur::finances::eleves::rattraper_frais;
    use coeur::finances::{DemandeTarif, DemandeTypeFrais, declarer_type_frais, poser_tarif};
    use domaine::enums::CategorieFrais;
    declarer_type_frais(
        pool,
        &m.ctx,
        &DemandeTypeFrais {
            code: code.into(),
            libelle: libelle.into(),
            categorie: CategorieFrais::Tenue,
            obligatoire: true,
        },
    )
    .await
    .expect("type");
    poser_tarif(
        pool,
        &m.ctx,
        &DemandeTarif {
            annee: m.annee,
            type_frais: code.into(),
            cycle: None,
            niveau: None,
            montant,
        },
    )
    .await
    .expect("tarif");
    rattraper_frais(pool, &m.ctx, m.annee)
        .await
        .expect("rattrapage");
}

/// Bah 12 puis 14 (13 sur l'année), Camara 8 puis 9 (8,5), Diallo sans note ; les deux
/// trimestres clôturés si `tout`, sinon le premier seulement. L'année est en cours.
pub async fn une_annee_notee(pool: &PgPool, m: &Monde, tout: bool) {
    let (a, b) = (m.eleves[0], m.eleves[1]);
    let v: i64 = sqlx::query_scalar("SELECT version FROM annee_scolaire WHERE id = $1")
        .bind(m.annee.0)
        .fetch_one(pool)
        .await
        .expect("version");
    demarrer_annee(pool, &m.ctx, m.annee, v)
        .await
        .expect("démarrer");
    let t1 = evaluation(pool, &m.ctx, m.maths, "COMPO", date!(2026 - 12 - 10)).await;
    noter(pool, &m.ctx, t1, &[notee(a, "12"), notee(b, "8")]).await;
    let t2 = evaluation(pool, &m.ctx, m.maths, "COMPO", date!(2027 - 03 - 10)).await;
    noter(pool, &m.ctx, t2, &[notee(a, "14"), notee(b, "9")]).await;
    cloturer_periode(pool, &m.ctx, m.t1, true)
        .await
        .expect("T1");
    if tout {
        cloturer_periode(pool, &m.ctx, m.t2, true)
            .await
            .expect("T2");
    }
}
