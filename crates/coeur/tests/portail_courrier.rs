//! D-116 : le courrier d'une famille. Les messages de l'école (D129, D132), les demandes qu'elle
//! envoie (D78) et le formulaire tout fait. Envoyés et traités ici sur la même base ; le chemin par
//! le cloud est dans `synchro/tests/portail_http.rs`.

mod commun;

use coeur::Erreur;
use coeur::acces::affectations::ajuster_permission;
use coeur::discipline::adopter_types_proposes;
use coeur::discipline::sanctions::{DemandeSanction, prononcer_sanction};
use coeur::messages::boites::lire_message_portail;
use coeur::messages::ecriture::{NouveauMessage, annuler_message, ecrire_message};
use coeur::portail::accueil::accueil;
use coeur::portail::courrier;
use coeur::portail::demandes::{
    Decision, DemandeEnvoyee, NouvelleDemande, Objet, envoyer_demande, prendre_en_charge,
    retirer_demande, traiter_demande,
};
use coeur::portail::dossier::{LignePage, PagePortail, Porte, dossier, page};
use coeur::portail::ecrire::{EcranEcrire, ecran};
use coeur::portail::lecture;
use coeur::portail::rattachement::FicheCompte;
use commun::notes::{Monde, code, preparer};
use commun::portail::{appel, compte, manque, mere, recu, tuteur};
use commun::{cloturer_d_office, compter, executer};
use domaine::enums::{DemiJournee, PublicMessage, TypeAbsence};
use domaine::id::{DemandePortailId, DestinataireMessageId, EleveId, InscriptionId, UtilisateurId};
use sqlx::PgPool;
use time::macros::{date, datetime};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

/// Les envois sont datés par la base : on lit à la même heure qu'elle.
fn maintenant() -> OffsetDateTime {
    OffsetDateTime::now_utc()
}

fn o(t: &str) -> String {
    t.replace('\u{a0}', " ")
}

async fn lire(pool: &PgPool, u: UtilisateurId, nom: &str, choix: Option<&str>) -> PagePortail {
    courrier::page(pool, u, nom, choix, maintenant())
        .await
        .expect("page")
}

/// La page qu'une ligne ou un bouton ouvre, telle que l'écran la demande.
async fn suivre(pool: &PgPool, u: UtilisateurId, p: &Porte) -> PagePortail {
    assert_eq!(p.ecran, "page");
    match p.inscription {
        None => lire(pool, u, p.page, Some(&p.choix)).await,
        Some(i) => page(pool, u, i, p.page, Some(&p.choix), maintenant())
            .await
            .expect("page"),
    }
}

async fn ouvrir(pool: &PgPool, u: UtilisateurId, p: &Porte) -> EcranEcrire {
    assert_eq!(p.ecran, "ecrire");
    ecran(
        pool,
        u,
        p.inscription,
        Some(p.page),
        Some(&p.choix),
        maintenant(),
    )
    .await
    .expect("écran")
}

/// « titre | mot | état | ton ».
fn dire(l: &LignePage) -> String {
    o(&format!(
        "{} | {} | {} | {}",
        l.titre,
        l.mot.as_deref().unwrap_or("-"),
        l.etat.as_deref().unwrap_or("-"),
        l.ton
    ))
}

fn groupes(p: &PagePortail) -> Vec<(String, Vec<String>)> {
    p.groupes
        .iter()
        .map(|g| (g.titre.clone(), g.lignes.iter().map(dire).collect()))
        .collect()
}

/// « titre · détail » de chaque choix.
fn choix(e: &EcranEcrire) -> Vec<String> {
    e.choix
        .iter()
        .map(|c| {
            o(&format!(
                "{} · {}",
                c.ligne.titre,
                c.ligne.detail.as_deref().unwrap_or("-")
            ))
        })
        .collect()
}

/// Ce que l'écran renvoie : le formulaire tel quel, avec ce qui est rempli.
fn remplir(e: &EcranEcrire, texte: &str) -> NouvelleDemande {
    let f = e.formulaire.as_ref().expect("formulaire");
    NouvelleDemande {
        inscription: f.inscription,
        objet: f.objet.clone().expect("objet"),
        contenu: texte.into(),
        cle: Some(f.cle),
    }
}

async fn envoyer(pool: &PgPool, u: UtilisateurId, d: &NouvelleDemande) -> DemandePortailId {
    envoyer_demande(pool, u, d).await.expect("envoyer").id
}

async fn repondre(
    pool: &PgPool,
    m: &Monde,
    d: DemandePortailId,
    accepter: bool,
    reponse: Option<&str>,
    appliquer: bool,
) {
    let decision = Decision {
        accepter,
        reponse: reponse.map(str::to_owned),
        appliquer,
        motif: None,
    };
    traiter_demande(pool, &m.ctx, d, &decision)
        .await
        .expect("traiter");
}

async fn demande(pool: &PgPool, u: UtilisateurId, d: DemandePortailId) -> PagePortail {
    lire(pool, u, "demande", Some(&d.0.to_string())).await
}

async fn absent(pool: &PgPool, m: &Monde, i: InscriptionId, jour: i64, demi: DemiJournee) {
    let quand = datetime!(2026-11-01 08:00 UTC)
        + Duration::days(jour - 1)
        + Duration::hours(if demi == DemiJournee::Matin { 0 } else { 7 });
    appel(
        pool,
        m,
        quand,
        demi,
        vec![manque(i, TypeAbsence::Absence, None)],
    )
    .await;
}

fn message(m: &Monde, i: Option<InscriptionId>, objet: &str, contenu: &str) -> NouveauMessage {
    NouveauMessage {
        annee: m.annee,
        public: match i {
            Some(_) => PublicMessage::TuteursEleve,
            None => PublicMessage::Classe,
        },
        inscription: i,
        classe: i.is_none().then_some(m.cm2a),
        niveau: None,
        cycle: None,
        objet: Some(objet.into()),
        contenu: contenu.into(),
        canaux_externes: Vec::new(),
        forme_externe: None,
        contact_principal_seulement: false,
    }
}

async fn compte_eleve(pool: &PgPool, m: &Monde, i: InscriptionId) -> UtilisateurId {
    let e: Uuid = sqlx::query_scalar("SELECT eleve_id FROM inscription WHERE id = $1")
        .bind(i.0)
        .fetch_one(pool)
        .await
        .expect("élève");
    compte(pool, m, FicheCompte::Eleve(EleveId(e)), "Alpha", "Bah").await
}

/// La mère de Bah suit aussi Camara : même fiche de tuteur, deux enfants.
async fn deux_enfants(pool: &PgPool, m: &Monde) {
    let bah = tuteur(pool, m.eleves[0]).await;
    executer(
        pool,
        &format!(
            "UPDATE tutelle SET tuteur_id = '{}' WHERE inscription_id = '{}'",
            bah.0, m.eleves[1].0
        ),
    )
    .await;
}

async fn faits(pool: &PgPool, u: UtilisateurId) -> Vec<String> {
    accueil(pool, u, maintenant())
        .await
        .expect("accueil")
        .courrier
        .iter()
        .map(|c| {
            assert!(!c.ouvre.page.is_empty() || c.ouvre.ecran == "ecrire");
            format!("{} · {} · {}", c.fait.titre, c.fait.texte, c.fait.ton)
        })
        .collect()
}

/// D129, D132, D-038 : non lus d'abord, lus en les ouvrant ; pas de réponse, mais où écrire ;
/// retiré, il quitte la boîte et le dit.
#[sqlx::test(migrations = false)]
async fn les_messages_de_l_ecole(pool: PgPool) {
    let m = preparer(&pool).await;
    let bah = m.eleves[0];
    let elle = mere(&pool, &m).await;
    recu(&pool, &m, maintenant()).await;

    let p = lire(&pool, elle, "messages", None).await;
    assert_eq!(p.titre, "Messages de l'école");
    assert!(p.eleve.is_empty() && p.groupes.is_empty() && !p.ancien);
    assert!(
        p.vide
            .as_deref()
            .is_some_and(|v| v.starts_with("Aucun message pour le moment."))
    );
    assert!(p.fraicheur.starts_with("À jour : aujourd'hui à "));
    assert_eq!(
        faits(&pool, elle).await,
        [
            "Messages de l'école · Aucun message · neutre",
            "Mes demandes · Écrire à l'école · neutre",
        ]
    );

    ecrire_message(
        &pool,
        &m.ctx,
        &message(
            &m,
            None,
            "Réunion",
            "Réunion des parents\nsamedi à 9 heures.",
        ),
    )
    .await
    .expect("collectif");
    let perso = ecrire_message(
        &pool,
        &m.ctx,
        &message(&m, Some(bah), "Lunettes", "Aïssatou a oublié ses lunettes."),
    )
    .await
    .expect("individuel");
    // Celui d'une autre famille n'arrive jamais ici.
    ecrire_message(
        &pool,
        &m.ctx,
        &message(&m, Some(m.eleves[1]), "Autre", "Pour une autre."),
    )
    .await
    .expect("autre");

    assert_eq!(
        faits(&pool, elle).await[0],
        "Messages de l'école · 2 nouveaux messages · info"
    );
    let p = lire(&pool, elle, "messages", None).await;
    assert_eq!(
        groupes(&p),
        [(
            "À lire".to_owned(),
            vec![
                "Lunettes | Aïssatou a oublié ses lunettes. | - | neutre".to_owned(),
                "Réunion | Réunion des parents samedi à 9 heures. | - | neutre".into(),
            ]
        )]
    );
    let detail = p.groupes[0].lignes[0].detail.clone().expect("détail");
    assert!(
        detail.starts_with("Aïssatou BAH · aujourd'hui à "),
        "{detail}"
    );
    let detail = p.groupes[0].lignes[1].detail.clone().expect("détail");
    assert!(detail.starts_with("Aujourd'hui à "), "{detail}");

    // Ouvert : le texte tel qu'écrit, à propos de qui, et où répondre.
    let porte = p.groupes[0].lignes[0].ouvre.clone().expect("porte");
    let lu = suivre(&pool, elle, &porte).await;
    assert_eq!(
        (lu.titre.as_str(), lu.eleve.as_str()),
        ("Lunettes", "Aïssatou BAH")
    );
    assert!(
        lu.classe
            .starts_with("Groupe scolaire Kaloum\nAujourd'hui à ")
    );
    assert_eq!(
        lu.groupes[0].texte.as_deref(),
        Some("Aïssatou a oublié ses lunettes.")
    );
    assert!(lu.a_lire);
    assert_eq!(
        lu.remarque.as_deref(),
        Some("On ne répond pas à ce message. Pour dire quelque chose à l'école :")
    );
    assert_eq!(lu.gestes[0].ouvre.inscription, Some(bah), "son formulaire");
    let collectif = p.groupes[0].lignes[1].ouvre.clone().expect("porte");
    let c = suivre(&pool, elle, &collectif).await;
    assert_eq!(
        c.groupes[0].texte.as_deref(),
        Some("Réunion des parents\nsamedi à 9 heures.")
    );
    assert_eq!(
        (c.eleve.as_str(), c.gestes[0].ouvre.inscription),
        ("", None)
    );

    // Lire ne marque rien ; l'écran le dit ensuite, une ou deux fois.
    let id = DestinataireMessageId(porte.choix.parse().expect("id"));
    assert_eq!(
        compter(&pool, "SELECT count(*) FROM lecture_message").await,
        0
    );
    for _ in 0..2 {
        lire_message_portail(&pool, elle, id).await.expect("lu");
    }
    assert!(!suivre(&pool, elle, &porte).await.a_lire);
    let p = lire(&pool, elle, "messages", None).await;
    let titres: Vec<_> = p.groupes.iter().map(|g| g.titre.as_str()).collect();
    assert_eq!(titres, ["À lire", "Déjà lus"]);
    assert_eq!(
        faits(&pool, elle).await[0],
        "Messages de l'école · 1 nouveau message · info"
    );

    // Annulé après lecture : il quitte la boîte, et la page dit pourquoi. Celui d'une autre : rien.
    let perso = perso.id.expect("écrit");
    let version: i64 = sqlx::query_scalar("SELECT version FROM message WHERE id = $1")
        .bind(perso.0)
        .fetch_one(&pool)
        .await
        .expect("version");
    annuler_message(&pool, &m.ctx, perso, version)
        .await
        .expect("annuler");
    let p = lire(&pool, elle, "messages", None).await;
    assert_eq!(p.groupes.len(), 1);
    let ouvrir =
        async |u, c: &str| courrier::page(&pool, u, "message", Some(c), maintenant()).await;
    assert_eq!(code(ouvrir(elle, &porte.choix).await), "MESSAGE_RETIRE");
    assert_eq!(
        code(lire_message_portail(&pool, elle, id).await),
        "MESSAGE_RETIRE"
    );
    let autre: Uuid = sqlx::query_scalar(
        "SELECT d.id FROM destinataire_message d JOIN message m ON m.id = d.message_id WHERE m.objet = 'Autre'",
    )
    .fetch_one(&pool)
    .await
    .expect("autre");
    assert_eq!(code(ouvrir(elle, &autre.to_string()).await), "INTROUVABLE");
    assert_eq!(code(ouvrir(elle, "n'importe quoi").await), "INTROUVABLE");

    // L'élève n'a pas de boîte (D131) ; l'école qui ferme la rubrique non plus.
    let lui = compte_eleve(&pool, &m, bah).await;
    let p = lire(&pool, lui, "messages", None).await;
    assert_eq!(
        p.vide.as_deref(),
        Some("L'école écrit à tes parents, sur leur compte.")
    );
    assert!(faits(&pool, lui).await.is_empty());
    ajuster_permission(&pool, &m.ctx, "parent", lecture::MESSAGES, false)
        .await
        .expect("ajuster");
    let p = lire(&pool, elle, "messages", None).await;
    assert!(p.vide.is_some_and(|v| v.contains("secrétariat")));
    assert_eq!(faits(&pool, elle).await.len(), 1, "écrire seulement");
}

/// Trente messages lus, puis les plus anciens ; aucun non lu ne se cache.
#[sqlx::test(migrations = false)]
async fn les_plus_anciens(pool: PgPool) {
    let m = preparer(&pool).await;
    let elle = mere(&pool, &m).await;
    for k in 0..33 {
        ecrire_message(
            &pool,
            &m.ctx,
            &message(&m, None, &format!("Avis {k}"), "Bonjour."),
        )
        .await
        .expect("message");
    }
    let p = lire(&pool, elle, "messages", None).await;
    assert_eq!((p.groupes[0].lignes.len(), p.suite.is_some()), (33, false));
    for (n, l) in p.groupes[0].lignes.iter().rev().enumerate() {
        if n == 30 {
            let p = lire(&pool, elle, "messages", None).await;
            assert_eq!((p.groupes[1].lignes.len(), p.suite), (30, None));
        }
        let id = l.ouvre.as_ref().expect("porte").choix.parse().expect("id");
        lire_message_portail(&pool, elle, DestinataireMessageId(id))
            .await
            .expect("lu");
    }
    let p = lire(&pool, elle, "messages", None).await;
    assert_eq!(p.groupes[0].lignes.len(), 30);
    assert_eq!(p.groupes[0].lignes[0].titre, "Avis 32");
    let s = p.suite.expect("suite");
    assert_eq!(s.libelle, "Voir les plus anciens");
    let p = lire(&pool, elle, "messages", Some(&s.code)).await;
    assert_eq!((p.groupes[0].lignes.len(), p.suite.is_some()), (33, false));
}

/// D78, D51, D58 : de la ligne de l'absence au formulaire, à l'envoi, à la réponse ; et ce que
/// chaque page en dit ensuite, aux deux parents.
#[sqlx::test(migrations = false)]
async fn une_absence_expliquee(pool: PgPool) {
    let m = preparer(&pool).await;
    let bah = m.eleves[0];
    let elle = mere(&pool, &m).await;
    absent(&pool, &m, bah, 2, DemiJournee::Matin).await;
    absent(&pool, &m, bah, 2, DemiJournee::ApresMidi).await;
    absent(&pool, &m, bah, 9, DemiJournee::Matin).await;
    let absences = async |u| {
        page(&pool, u, bah, "absences", None, maintenant())
            .await
            .expect("absences")
    };
    let p = absences(elle).await;
    let l = &p.groupes[0].lignes;
    assert_eq!(l.len(), 3);
    let e = ouvrir(&pool, elle, l[2].ouvre.as_ref().expect("porte")).await;
    assert_eq!(e.titre, "Expliquer une absence");
    assert_eq!(e.eleve, "Aïssatou BAH");
    assert_eq!(e.classe, "CM2 A · 2026-2027\nGroupe scolaire Kaloum");
    let f = e.formulaire.as_ref().expect("formulaire");
    assert_eq!(f.sujet.as_deref(), Some("Absence du lundi 02/11/2026"));
    assert_eq!(f.motifs[0].libelle, "Maladie");
    assert_eq!(f.motifs.last().map(|m| m.code.as_str()), Some("AUTRE"));
    assert!(!f.texte.as_ref().expect("texte").obligatoire && !f.telephone);
    // D51 : le délai est dit avant, et n'empêche rien.
    assert_eq!(
        e.phrase.as_deref(),
        Some(
            "L'école demande une explication dans les 7 jours. Celle-ci arrive plus tard : elle décidera."
        )
    );

    // [HYPOTHÈSE] ni raison ni mots : rien ne part.
    let vide = remplir(&e, " ");
    assert_eq!(
        code(envoyer_demande(&pool, elle, &vide).await),
        "EXPLICATION_VIDE"
    );
    let mut d = remplir(&e, "");
    if let Objet::JustificationAbsence { motif, .. } = &mut d.objet {
        *motif = Some("MALADIE".into());
    }
    let envoyee: DemandeEnvoyee = envoyer_demande(&pool, elle, &d).await.expect("envoyer");
    assert_eq!(
        (envoyee.phrase, envoyee.id.0),
        ("C'est envoyé.", d.cle.expect("clé"))
    );

    // Toute la journée est en attente ; toucher la ligne relit la demande.
    let p = absences(elle).await;
    let etats: Vec<_> = p.groupes[0].lignes.iter().map(dire).collect();
    assert_eq!(etats[0], "Lundi 09/11/2026 | - | À expliquer | attention");
    assert!(
        etats[1].ends_with("| neutre") || etats[1].ends_with("| info"),
        "{etats:?}"
    );
    assert_eq!(etats[1], etats[2], "matin et après-midi");
    assert_eq!(p.chiffres[1].valeur, "1", "à expliquer");
    let sienne = suivre(
        &pool,
        elle,
        p.groupes[0].lignes[1].ouvre.as_ref().expect("porte"),
    )
    .await;
    assert_eq!(sienne.titre, "Absence expliquée");
    assert_eq!(
        sienne.phrase.as_deref(),
        Some(
            "L'école recevra votre demande quand elle se connectera à Internet. Sa réponse s'affichera ici."
        )
    );
    assert_eq!(
        sienne.groupes[0].lignes[0].titre,
        "Absence du lundi 02/11/2026"
    );
    assert_eq!(
        sienne.groupes[0].lignes[0].detail.as_deref(),
        Some("Raison : Maladie")
    );
    assert_eq!(sienne.gestes[0].libelle, "Retirer cette demande");
    // L'école s'est connectée depuis : on ne promet pas la même chose.
    recu(&pool, &m, maintenant() + Duration::minutes(5)).await;
    let vue = demande(&pool, elle, envoyee.id).await;
    assert!(
        vue.phrase
            .is_some_and(|t| t.contains("s'est connectée depuis"))
    );

    // L'autre parent voit l'attente, sans pouvoir lire ce que la mère a écrit ni en renvoyer une.
    let pere = commun::portail::second_parent(&pool, &m, bah, "Ibrahima").await;
    let p = absences(pere).await;
    assert_eq!(
        p.groupes[0].lignes.iter().map(dire).collect::<Vec<_>>(),
        etats
    );
    assert!(p.groupes[0].lignes[1].ouvre.is_none());
    assert_eq!(
        code(
            courrier::page(
                &pool,
                pere,
                "demande",
                Some(&envoyee.id.0.to_string()),
                maintenant()
            )
            .await
        ),
        "INTROUVABLE"
    );
    assert!(lire(&pool, pere, "demandes", None).await.groupes.is_empty());
    let mut deuxieme = d.clone();
    deuxieme.cle = Some(Uuid::now_v7());
    assert_eq!(
        code(envoyer_demande(&pool, pere, &deuxieme).await),
        "DEMANDE_DEJA_ENVOYEE"
    );

    // Refusée : la raison se lit, et l'absence s'explique de nouveau.
    prendre_en_charge(&pool, &m.ctx, envoyee.id)
        .await
        .expect("prise");
    let vue = demande(&pool, elle, envoyee.id).await;
    assert_eq!(
        vue.phrase.as_deref(),
        Some("L'école l'a lue et s'en occupe.")
    );
    repondre(
        &pool,
        &m,
        envoyee.id,
        false,
        Some("Il faut un mot du médecin."),
        false,
    )
    .await;
    let vue = demande(&pool, elle, envoyee.id).await;
    assert_eq!(
        vue.phrase.as_deref(),
        Some("Refusée. L'école dit pourquoi.")
    );
    assert_eq!(vue.groupes.len(), 2, "une raison choisie, pas de texte");
    assert_eq!(vue.groupes[1].titre, "Réponse de l'école");
    assert_eq!(
        vue.groupes[1].texte.as_deref(),
        Some("Il faut un mot du médecin.")
    );
    let tout = serde_json::to_string(&vue).expect("json");
    assert!(
        !tout.contains("Directeur") && !tout.contains("traitee_par"),
        "qui a répondu reste à l'école : {tout}"
    );
    assert_eq!(vue.gestes.len(), 1);
    assert_eq!(vue.gestes[0].libelle, "Expliquer autrement");
    assert_eq!(
        dire(&absences(elle).await.groupes[0].lignes[1]),
        "Lundi 02/11/2026 | - | Refusée | attention"
    );
    let e = ouvrir(&pool, elle, &vue.gestes[0].ouvre).await;
    let encore = envoyer(
        &pool,
        elle,
        &remplir(&e, "Le mot du médecin est au secrétariat."),
    )
    .await;
    // Repartie : la première demande ne propose plus de recommencer.
    assert!(demande(&pool, elle, envoyee.id).await.gestes.is_empty());

    // Acceptée sans rien noter : on dit ce qui est vrai (D78). Puis l'absence est justifiée.
    repondre(&pool, &m, encore, true, None, false).await;
    let vue = demande(&pool, elle, encore).await;
    assert_eq!(
        vue.phrase.as_deref(),
        Some("Acceptée. L'école n'a pas encore noté l'absence comme justifiée.")
    );
    assert!(vue.gestes.is_empty());
    assert_eq!(
        (vue.groupes.len(), vue.groupes[1].texte.as_deref()),
        (2, Some("Le mot du médecin est au secrétariat.")),
        "ce dont on parle, puis ce qui a été écrit ; pas de réponse"
    );
    executer(
        &pool,
        "UPDATE absence SET statut = 'justifiee', justificatif = 'autre', decidee_par = modifie_par, decidee_le = now(),
                motif_absence_id = (SELECT id FROM motif_absence WHERE code = 'MALADIE') WHERE date = '2026-11-02'",
    )
    .await;
    assert_eq!(
        demande(&pool, elle, encore).await.phrase.as_deref(),
        Some("Acceptée : l'absence est justifiée.")
    );
    let p = absences(elle).await;
    assert!(p.groupes[0].lignes[1].ouvre.is_none());

    // Le 9, l'appel est corrigé après la réponse : il n'y a plus d'absence ce jour-là.
    let e = ouvrir(
        &pool,
        elle,
        p.groupes[0].lignes[0].ouvre.as_ref().expect("porte"),
    )
    .await;
    let neuf = envoyer(&pool, elle, &remplir(&e, "Elle était là.")).await;
    repondre(&pool, &m, neuf, true, None, false).await;
    appel(
        &pool,
        &m,
        datetime!(2026-11-09 08:30 UTC),
        DemiJournee::Matin,
        Vec::new(),
    )
    .await;
    assert_eq!(
        demande(&pool, elle, neuf).await.phrase.as_deref(),
        Some("Acceptée : l'appel a été corrigé, il n'y a plus d'absence ce jour-là.")
    );
    // Une porte d'hier ne promet rien : l'absence n'est plus là.
    let e = ouvrir(
        &pool,
        elle,
        p.groupes[0].lignes[0].ouvre.as_ref().expect("porte"),
    )
    .await;
    assert_eq!(e.formulaire, None);
    assert_eq!(
        e.vide.as_deref(),
        Some("Cette absence n'est plus à expliquer.")
    );
}

/// « Écrire à l'école » : l'enfant, puis ce qu'on veut dire ; seulement ce qui a un sens.
#[sqlx::test(migrations = false)]
async fn ce_qu_on_peut_demander(pool: PgPool) {
    let m = preparer(&pool).await;
    let (bah, camara) = (m.eleves[0], m.eleves[1]);
    let elle = mere(&pool, &m).await;
    let depart = async |i, objet: Option<&str>, cible: Option<&str>| {
        ecran(&pool, elle, i, objet, cible, maintenant()).await
    };

    // Un seul enfant : on ne le demande pas.
    let e = depart(None, None, None).await.expect("écran");
    assert_eq!(e.phrase.as_deref(), Some("De quoi s'agit-il\u{a0}?"));
    assert_eq!(e.eleve, "Aïssatou BAH");
    assert_eq!(
        choix(&e),
        [
            "Un message · Une question, une information à donner",
            "Changer mon numéro · L'école n'a pas votre numéro",
        ]
    );

    adopter_types_proposes(&pool, &m.ctx).await.expect("types");
    absent(&pool, &m, bah, 2, DemiJournee::Matin).await;
    absent(&pool, &m, bah, 9, DemiJournee::Matin).await;
    let sanction = prononcer_sanction(
        &pool,
        &m.ctx,
        &DemandeSanction {
            inscription: bah,
            type_sanction: "AVERT_ECRIT".into(),
            incident: None,
            motif: "Bavardage".into(),
            date_decision: Some(date!(2026 - 11 - 10)),
            date_debut: None,
            date_fin: None,
            tuteur_informe: None,
            conseil: None,
        },
    )
    .await
    .expect("sanction")
    .id;
    executer(
        &pool,
        "UPDATE tuteur SET telephone = '+224622000211' WHERE nom = 'Bah'",
    )
    .await;
    deux_enfants(&pool, &m).await;

    let e = depart(None, None, None).await.expect("écran");
    assert_eq!(e.phrase.as_deref(), Some("À propos de quel enfant\u{a0}?"));
    assert!(e.eleve.is_empty() && e.formulaire.is_none());
    assert_eq!(
        choix(&e),
        [
            "Aïssatou BAH · CM2 A · 2026-2027\nGroupe scolaire Kaloum",
            "Aïssatou CAMARA · CM2 A · 2026-2027\nGroupe scolaire Kaloum",
        ]
    );
    let e = ouvrir(&pool, elle, e.choix[0].ligne.ouvre.as_ref().expect("porte")).await;
    assert_eq!(
        choix(&e),
        [
            "Un message · Une question, une information à donner",
            "Expliquer une absence · 2 journées à expliquer",
            "Changer mon numéro · L'école a le 622 00 02 11",
            "Contester une sanction · 1 sanction",
        ]
    );
    let porte = |k: usize| e.choix[k].ligne.ouvre.clone().expect("porte");
    let quelle = ouvrir(&pool, elle, &porte(1)).await;
    assert_eq!(quelle.phrase.as_deref(), Some("Quelle absence\u{a0}?"));
    assert_eq!(
        choix(&quelle),
        ["Lundi 09/11/2026 · -", "Lundi 02/11/2026 · -"]
    );

    // Un numéro : celui que l'école a déjà ne part pas ; le même ne part pas deux fois.
    let f = ouvrir(&pool, elle, &porte(2)).await;
    assert!(f.formulaire.as_ref().is_some_and(|f| f.telephone));
    let avec = |t: &str| NouvelleDemande {
        objet: Objet::ModificationContact {
            telephone: t.into(),
        },
        ..remplir(&f, "")
    };
    assert_eq!(
        code(envoyer_demande(&pool, elle, &avec("622 00 02 11")).await),
        "NUMERO_DEJA_CONNU"
    );
    let numero = envoyer(&pool, elle, &avec("628 11 22 33")).await;
    let autre_cle = NouvelleDemande {
        cle: None,
        ..avec("628112233")
    };
    assert_eq!(
        code(envoyer_demande(&pool, elle, &autre_cle).await),
        "DEMANDE_DEJA_ENVOYEE"
    );
    repondre(&pool, &m, numero, true, None, true).await;
    assert_eq!(
        demande(&pool, elle, numero).await.phrase.as_deref(),
        Some("Acceptée : l'école a votre nouveau numéro.")
    );
    // Changé depuis au secrétariat : on ne dit plus que l'école a celui-ci.
    executer(
        &pool,
        "UPDATE tuteur SET telephone = '+224620000000' WHERE nom = 'Bah'",
    )
    .await;
    assert_eq!(
        demande(&pool, elle, numero).await.phrase.as_deref(),
        Some("Acceptée.")
    );

    // La sanction : une seule, donc son formulaire tout de suite ; contestée une fois.
    let f = ouvrir(&pool, elle, &porte(3)).await;
    assert_eq!(
        f.formulaire.as_ref().and_then(|f| f.sujet.as_deref()),
        Some("Avertissement écrit du mardi 10/11/2026")
    );
    let discipline = async || {
        page(&pool, elle, bah, "discipline", None, maintenant())
            .await
            .expect("discipline")
    };
    let p = discipline().await;
    assert!(p.remarque.is_some());
    assert_eq!(
        p.groupes[0].lignes[0]
            .ouvre
            .as_ref()
            .map(|o| o.choix.clone()),
        Some(sanction.0.to_string())
    );
    let recours = envoyer(&pool, elle, &remplir(&f, "Il ne parlait pas.")).await;
    let p = discipline().await;
    assert_eq!(p.remarque, None);
    let porte_recours = p.groupes[0].lignes[0].ouvre.clone().expect("porte");
    assert_eq!(porte_recours.choix, recours.0.to_string());
    assert_eq!(
        suivre(&pool, elle, &porte_recours).await.titre,
        "Sanction contestée"
    );
    let e = depart(
        Some(bah),
        Some("recours_sanction"),
        Some(&sanction.0.to_string()),
    )
    .await
    .expect("écran");
    assert_eq!(
        e.vide.as_deref(),
        Some("Cette sanction ne se conteste plus.")
    );

    // Les portes fermées : l'enfant d'une autre, un genre inconnu, la demande d'une autre.
    assert_eq!(
        code(depart(Some(m.eleves[2]), None, None).await),
        "DOSSIER_FERME"
    );
    assert_eq!(
        code(depart(Some(bah), Some("argent"), None).await),
        "INTROUVABLE"
    );
    assert_eq!(
        code(depart(Some(bah), Some("retrait"), None).await),
        "INTROUVABLE"
    );
    // Un retard ne s'explique pas par un formulaire.
    appel(
        &pool,
        &m,
        datetime!(2026-11-12 08:10 UTC),
        DemiJournee::Matin,
        vec![manque(camara, TypeAbsence::Retard, Some(5))],
    )
    .await;
    let e = depart(Some(camara), Some("justification_absence"), None)
        .await
        .expect("écran");
    assert_eq!(e.vide.as_deref(), Some("Aucune absence à expliquer."));
    // L'absence de Bah, demandée pour Camara : rien (D79).
    let e = depart(
        Some(camara),
        Some("justification_absence"),
        Some(&quelle.choix[0].ligne.ouvre.as_ref().expect("porte").choix),
    )
    .await
    .expect("écran");
    assert!(e.formulaire.is_none());

    // L'élève, puis l'école qui ne reçoit rien : on dit à qui parler, et aucun bouton ne reste.
    let lui = compte_eleve(&pool, &m, bah).await;
    let e = ecran(&pool, lui, None, None, None, maintenant())
        .await
        .expect("écran");
    assert_eq!(
        e.vide.as_deref(),
        Some("Tes parents écrivent à l'école, depuis leur compte.")
    );
    let d = dossier(&pool, lui, bah, maintenant())
        .await
        .expect("dossier");
    assert!(d.gestes.is_empty());
    let d = dossier(&pool, elle, bah, maintenant())
        .await
        .expect("dossier");
    assert_eq!(d.gestes[0].libelle, "Écrire à l'école");
    ajuster_permission(&pool, &m.ctx, "parent", lecture::DEMANDER, false)
        .await
        .expect("ajuster");
    let e = depart(None, None, None).await.expect("écran");
    assert!(e.vide.is_some_and(|v| v.contains("secrétariat")));
    let d = dossier(&pool, elle, bah, maintenant())
        .await
        .expect("dossier");
    assert!(d.gestes.is_empty());
    assert!(discipline().await.groupes[0].lignes[0].ouvre.is_none());
    assert_eq!(faits(&pool, elle).await.len(), 1, "les messages seulement");
}

/// « Mes demandes » : ce qui attend d'abord ; un message n'est ni accepté ni refusé (D-102) ;
/// retirée, elle le reste ; l'année close ne répond plus.
#[sqlx::test(migrations = false)]
async fn mes_demandes(pool: PgPool) {
    let m = preparer(&pool).await;
    let bah = m.eleves[0];
    let elle = mere(&pool, &m).await;
    let p = lire(&pool, elle, "demandes", None).await;
    assert_eq!(p.vide.as_deref(), Some("Aucune demande envoyée."));
    assert_eq!(p.gestes[0].libelle, "Écrire à l'école");
    let nouveau = async |texte: &str| {
        let e = ecran(&pool, elle, Some(bah), Some("message"), None, maintenant())
            .await
            .expect("écran");
        assert!(
            e.formulaire
                .as_ref()
                .is_some_and(|f| f.texte.as_ref().is_some_and(|t| t.obligatoire))
        );
        envoyer(&pool, elle, &remplir(&e, texte)).await
    };
    let lue = nouveau("Merci pour tout.").await;
    let repondue = nouveau("À quelle heure est la réunion ?").await;
    let retiree = nouveau("Erreur").await;
    let attend = nouveau("Le bus est en retard aujourd'hui.").await;
    assert_eq!(
        faits(&pool, elle).await[1],
        "Mes demandes · 4 demandes en attente · info"
    );
    repondre(&pool, &m, lue, true, None, false).await;
    repondre(&pool, &m, repondue, true, Some("À 9 heures."), false).await;

    // Retirer se confirme ; la page dit ce qui se passe ensuite.
    let vue = demande(&pool, elle, retiree).await;
    let e = ouvrir(&pool, elle, &vue.gestes[0].ouvre).await;
    assert_eq!(e.titre, "Retirer cette demande\u{a0}?");
    let f = e.formulaire.as_ref().expect("formulaire");
    assert_eq!(
        (f.retrait, f.sujet.as_deref(), f.bouton, f.objet.as_ref()),
        (Some(retiree), Some("Erreur"), "Retirer", None)
    );
    assert_eq!(
        retirer_demande(&pool, elle, retiree)
            .await
            .expect("retirer")
            .phrase,
        "C'est fait."
    );
    let e = ouvrir(&pool, elle, &vue.gestes[0].ouvre).await;
    assert!(e.formulaire.is_none() && e.vide.is_some());

    let p = lire(&pool, elle, "demandes", None).await;
    assert_eq!(
        groupes(&p),
        [
            (
                "En attente de l'école".to_owned(),
                vec![
                    "Message à l'école | Le bus est en retard aujourd'hui. | Envoyée | info"
                        .to_owned()
                ]
            ),
            (
                "Terminées".into(),
                vec![
                    "Message à l'école | Erreur | Retirée | neutre".into(),
                    "Message à l'école | À quelle heure est la réunion ? | Répondu | bon".into(),
                    "Message à l'école | Merci pour tout. | Lu | bon".into(),
                ]
            )
        ]
    );
    assert_eq!(
        faits(&pool, elle).await[1],
        "Mes demandes · L'école a répondu · bon"
    );
    assert_eq!(
        demande(&pool, elle, lue).await.phrase.as_deref(),
        Some("L'école a lu votre message.")
    );
    let vue = demande(&pool, elle, repondue).await;
    assert_eq!(vue.phrase.as_deref(), Some("L'école a répondu."));
    assert_eq!(vue.groupes[1].texte.as_deref(), Some("À 9 heures."));
    // Une semaine après, la réponse n'est plus une nouvelle.
    let tard = accueil(&pool, elle, maintenant() + Duration::days(8))
        .await
        .expect("accueil");
    assert_eq!(tard.courrier[1].fait.texte, "1 demande en attente");

    // L'année se ferme sur une demande sans réponse : ni promesse, ni bouton.
    absent(&pool, &m, bah, 2, DemiJournee::Matin).await;
    absent(&pool, &m, bah, 3, DemiJournee::Matin).await;
    let e = ouvrir(
        &pool,
        elle,
        page(&pool, elle, bah, "absences", None, maintenant())
            .await
            .expect("absences")
            .groupes[0]
            .lignes[0]
            .ouvre
            .as_ref()
            .expect("porte"),
    )
    .await;
    let muette = envoyer(&pool, elle, &remplir(&e, "Elle était malade.")).await;
    cloturer_d_office(&pool, m.annee.0).await;
    // L'absence non plus n'attend rien ; la ligne mène encore à ce qu'on en avait dit.
    let p = page(&pool, elle, bah, "absences", None, maintenant())
        .await
        .expect("absences");
    assert_eq!(p.phrase, None);
    let non = p.chiffres.iter().find(|c| c.titre == "Non justifiées");
    assert_eq!(
        non.map(|c| (c.valeur.as_str(), c.ton)),
        Some(("2", "neutre"))
    );
    assert!(p.chiffres.iter().all(|c| c.titre != "À expliquer"));
    assert_eq!(
        p.groupes[0].lignes.iter().map(dire).collect::<Vec<_>>(),
        [
            "Mardi 03/11/2026 | - | Non justifiée | neutre",
            "Lundi 02/11/2026 | - | Non justifiée | neutre"
        ]
    );
    let porte = |n: usize| p.groupes[0].lignes[n].ouvre.clone();
    assert_eq!(porte(0).map(|x| x.choix), Some(muette.0.to_string()));
    assert_eq!(porte(1), None);
    let d = dossier(&pool, elle, bah, maintenant())
        .await
        .expect("dossier");
    let fait = d.rubriques.iter().find(|f| f.genre == "absences");
    assert_eq!(
        fait.map(|f| (f.texte.as_str(), f.detail.as_deref(), f.ton)),
        Some(("2 absences", Some("2 non justifiées"), "neutre"))
    );
    let vue = demande(&pool, elle, attend).await;
    assert_eq!(
        vue.phrase.as_deref(),
        Some("L'année s'est terminée sans réponse. Voir le secrétariat de l'école.")
    );
    assert!(vue.gestes.is_empty());
    let p = lire(&pool, elle, "demandes", None).await;
    assert_eq!(
        (p.groupes.len(), p.groupes[0].titre.as_str()),
        (1, "Terminées")
    );
    for l in &groupes(&p)[0].1[..2] {
        assert!(l.ends_with("Sans réponse | neutre"), "{l}");
    }
    assert!(p.gestes.is_empty());
    let e = ecran(&pool, elle, None, None, None, maintenant())
        .await
        .expect("écran");
    assert!(
        e.vide
            .is_some_and(|v| v.starts_with("L'année scolaire est terminée"))
    );
    assert_eq!(
        faits(&pool, elle).await[1],
        "Mes demandes · L'école a répondu · bon"
    );
}

/// Le réseau coupe après l'arrivée : le même formulaire renvoyé ne s'écrit qu'une fois, même
/// deux fois en même temps ; récrit entre-temps, la personne sait que le premier est parti.
#[sqlx::test(migrations = false)]
async fn un_envoi_repete_ne_compte_qu_une_fois(pool: PgPool) {
    let m = preparer(&pool).await;
    let bah = m.eleves[0];
    let elle = mere(&pool, &m).await;
    absent(&pool, &m, bah, 2, DemiJournee::Matin).await;
    let e = ecran(
        &pool,
        elle,
        Some(bah),
        Some("justification_absence"),
        None,
        maintenant(),
    )
    .await
    .expect("écran");
    let d = remplir(&e, "Elle avait de la fièvre.");
    for _ in 0..3 {
        let (a, b) = tokio::join!(
            envoyer_demande(&pool, elle, &d),
            envoyer_demande(&pool, elle, &d)
        );
        let (a, b) = (a.expect("envoi"), b.expect("envoi"));
        assert_eq!((a.id, a.hors_delai), (b.id, b.hors_delai));
        assert!(a.hors_delai);
    }
    let combien = "SELECT count(*) FROM demande_portail";
    assert_eq!(compter(&pool, combien).await, 1);
    let recrite = NouvelleDemande {
        contenu: "Elle est restée chez sa tante.".into(),
        ..d.clone()
    };
    let autre_raison = NouvelleDemande {
        objet: match &d.objet {
            Objet::JustificationAbsence { absence, .. } => Objet::JustificationAbsence {
                absence: *absence,
                motif: Some("MALADIE".into()),
            },
            x => x.clone(),
        },
        ..d.clone()
    };
    for x in [&recrite, &autre_raison] {
        assert_eq!(
            code(envoyer_demande(&pool, elle, x).await),
            "DEMANDE_DEJA_PARTIE"
        );
    }
    // La clé d'une autre personne n'ouvre rien.
    let pere = commun::portail::second_parent(&pool, &m, bah, "Ibrahima").await;
    let r: Result<_, Erreur> = envoyer_demande(&pool, pere, &d).await;
    assert_eq!(code(r), "DEMANDE_DEJA_PARTIE");
    // Retirée, elle ne revient pas en renvoyant le vieux formulaire.
    retirer_demande(&pool, elle, DemandePortailId(d.cle.expect("clé")))
        .await
        .expect("retirer");
    assert_eq!(
        code(envoyer_demande(&pool, elle, &d).await),
        "DEMANDE_DEJA_PARTIE"
    );
    assert_eq!(compter(&pool, combien).await, 1);
}

/// Une famille dans deux écoles (D74, D77) : chaque ligne dit laquelle, chacune a sa date ; on
/// n'écrit qu'à celle qui le permet encore.
#[sqlx::test(migrations = false)]
async fn deux_ecoles(pool: PgPool) {
    let m = preparer(&pool).await;
    let elle = mere(&pool, &m).await;
    recu(&pool, &m, maintenant() - Duration::minutes(2)).await;
    // La même famille dans une école voisine : tout est recopié, sauf la classe.
    let [ecole, annee, eleve, tuteur_la, place, tutelle] = [(); 6].map(|()| Uuid::now_v7());
    let copier = async |table: &str, d_ou: String, plus: String| {
        executer(
            &pool,
            // Toutes ses colonnes, sauf celles que la base calcule.
            &format!(
                "DO $$ DECLARE c text; BEGIN
                   SELECT string_agg(quote_ident(column_name), ', ') INTO c FROM information_schema.columns
                    WHERE table_name = '{table}' AND is_generated = 'NEVER';
                   EXECUTE replace($q$INSERT INTO {table} (#) SELECT # FROM (
                     SELECT (jsonb_populate_record(x, jsonb_build_object({plus}))).*
                       FROM {table} x WHERE {d_ou}) y$q$, '#', c);
                 END $$"
            ),
        )
        .await;
    };
    let ici = m.eleves[0].0;
    let dela = |c: &str| format!("id = (SELECT {c} FROM inscription WHERE id = '{ici}')");
    copier(
        "ecole",
        format!("id = '{}'", m.ctx.ecole_id.0),
        format!("'id', '{ecole}', 'nom', 'École voisine', 'code_officiel', NULL"),
    )
    .await;
    copier(
        "ecole_cycle",
        format!("ecole_id = '{}'", m.ctx.ecole_id.0),
        format!("'id', gen_random_uuid(), 'ecole_id', '{ecole}'"),
    )
    .await;
    copier(
        "annee_scolaire",
        format!("id = '{}'", m.annee.0),
        format!("'id', '{annee}', 'ecole_id', '{ecole}'"),
    )
    .await;
    copier(
        "eleve",
        dela("eleve_id"),
        format!("'id', '{eleve}', 'ecole_id', '{ecole}', 'prenom', 'Saran'"),
    )
    .await;
    copier(
        "tuteur",
        format!("id = (SELECT tuteur_id FROM tutelle WHERE inscription_id = '{ici}')"),
        format!("'id', '{tuteur_la}', 'ecole_id', '{ecole}'"),
    )
    .await;
    copier(
        "inscription",
        format!("id = '{ici}'"),
        format!(
            "'id', '{place}', 'ecole_id', '{ecole}', 'annee_scolaire_id', '{annee}', 'eleve_id', '{eleve}', 'classe_id', NULL, 'reparti_le', NULL"
        ),
    )
    .await;
    copier(
        "tutelle",
        format!("inscription_id = '{ici}'"),
        format!(
            "'id', '{tutelle}', 'ecole_id', '{ecole}', 'annee_scolaire_id', '{annee}', 'inscription_id', '{place}', 'tuteur_id', '{tuteur_la}'"
        ),
    )
    .await;

    let e = ecran(&pool, elle, None, None, None, maintenant())
        .await
        .expect("écran");
    assert_eq!(
        choix(&e),
        [
            "Aïssatou BAH · CM2 A · 2026-2027\nGroupe scolaire Kaloum",
            "Saran BAH · CM2, pas encore de classe · 2026-2027\nÉcole voisine"
        ]
    );
    for (i, texte) in [
        (m.eleves[0], "Pour ici"),
        (InscriptionId(place), "Pour là-bas"),
    ] {
        let e = ecran(&pool, elle, Some(i), Some("message"), None, maintenant())
            .await
            .expect("écran");
        envoyer(&pool, elle, &remplir(&e, texte)).await;
    }
    let p = lire(&pool, elle, "demandes", None).await;
    let details = |p: &PagePortail| {
        p.groupes[0]
            .lignes
            .iter()
            .map(|l| {
                let d = l.detail.clone().unwrap_or_default();
                d.split_once("\nAujourd'hui à ")
                    .expect("qui, puis quand")
                    .0
                    .to_owned()
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(
        details(&p),
        [
            "Saran BAH · École voisine",
            "Aïssatou BAH · Groupe scolaire Kaloum"
        ]
    );
    // Chaque école a sa date ; l'une n'a encore rien envoyé, et la page le signale.
    let (kaloum, voisine) = p.fraicheur.split_once('\n').expect("deux écoles");
    assert!(kaloum.starts_with("Groupe scolaire Kaloum. À jour : aujourd'hui à "));
    assert_eq!(voisine, "École voisine. L'école n'a encore rien envoyé.");
    assert!(p.ancien);

    ecrire_message(&pool, &m.ctx, &message(&m, None, "Réunion", "Samedi."))
        .await
        .expect("message");
    let p = lire(&pool, elle, "messages", None).await;
    assert_eq!(details(&p), ["Groupe scolaire Kaloum"]);

    // L'année de l'une est close : le bouton mène droit à l'enfant de l'autre.
    cloturer_d_office(&pool, m.annee.0).await;
    let e = ecran(&pool, elle, None, None, None, maintenant())
        .await
        .expect("écran");
    assert_eq!(
        (e.eleve.as_str(), e.classe.as_str()),
        (
            "Saran BAH",
            "CM2, pas encore de classe · 2026-2027\nÉcole voisine"
        )
    );
}
