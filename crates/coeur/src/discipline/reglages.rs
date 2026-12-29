//! Les règles de conduite telles que l'écran les pose (B40, D-099) : fautes et sanctions par leur
//! nom, sans code à choisir, et jamais par-dessus ce qu'un autre poste vient de changer.

use domaine::discipline::{PARAMETRER, fautes_proposees, sanctions_proposees};
use domaine::enums::{CategorieFaute, GraviteFaute, NatureSanction};
use domaine::id::{TypeFauteId, TypeSanctionId};
use domaine::texte::cle_de_comparaison;
use domaine::valeurs::Texte;
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use crate::acces::droits;
use crate::contexte::Contexte;
pub use crate::noms::Enregistre;
use crate::noms::{Nomme, chercher_nom, code_libre, verrou};
use crate::{Erreur, rejouer};

const FAUTE: &str = "FAUTE_MEME_NOM";
const SANCTION: &str = "SANCTION_MEME_NOM";

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FicheFaute {
    pub libelle: String,
    pub categorie: CategorieFaute,
    pub gravite: GraviteFaute,
}

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FicheSanction {
    pub libelle: String,
    pub nature: NatureSanction,
    /// Jours de cours au plus, pour une exclusion temporaire.
    pub duree_max_jours: Option<i64>,
    pub visible: bool,
}

async fn fautes_declarees(cx: &mut PgConnection, ctx: &Contexte) -> Result<Vec<Nomme>, Erreur> {
    verrou(cx, format!("types_faute:{}", ctx.ecole_id.0)).await?;
    Ok(sqlx::query_as!(
        Nomme,
        "SELECT id, code, libelle, actif FROM type_faute
          WHERE ecole_id = $1 AND deleted_at IS NULL ORDER BY libelle, id FOR UPDATE",
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?)
}

async fn sanctions_declarees(cx: &mut PgConnection, ctx: &Contexte) -> Result<Vec<Nomme>, Erreur> {
    verrou(cx, format!("types_sanction:{}", ctx.ecole_id.0)).await?;
    Ok(sqlx::query_as!(
        Nomme,
        "SELECT id, code, libelle, actif FROM type_sanction
          WHERE ecole_id = $1 AND deleted_at IS NULL ORDER BY libelle, id FOR UPDATE",
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?)
}

/// La ligne à écrire : celle du même nom, retirée, ou une nouvelle avec un code libre.
fn place(
    deja: &[Nomme],
    libelle: &Texte,
    defaut: &str,
    refus: &'static str,
) -> Result<(Uuid, String, bool), Erreur> {
    Ok(match chercher_nom(deja, libelle, None, refus)? {
        Some(n) => (n.id, n.code.clone(), true),
        None => {
            let pris: Vec<String> = deja.iter().map(|n| n.code.clone()).collect();
            let code = code_libre(libelle.as_str(), defaut, &pris);
            (Uuid::now_v7(), code, false)
        }
    })
}

// --- Fautes (D113) ------------------------------------------------------------------------------

pub async fn ajouter_faute(
    pool: &PgPool,
    ctx: &Contexte,
    f: &FicheFaute,
) -> Result<Enregistre<TypeFauteId>, Erreur> {
    let libelle = Texte::nouveau("libellé", &f.libelle)?;
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(PARAMETRER)?;
        let deja = fautes_declarees(&mut tx, ctx).await?;
        let (id, code, remis) = place(&deja, &libelle, "FAUTE", FAUTE)?;
        sqlx::query!(
            "INSERT INTO type_faute (id, ecole_id, code, libelle, categorie, gravite, modifie_par,
                                     appareil_id)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
             ON CONFLICT (id) DO UPDATE SET libelle = EXCLUDED.libelle, categorie = EXCLUDED.categorie,
                    gravite = EXCLUDED.gravite, actif = true,
                    modifie_par = EXCLUDED.modifie_par, appareil_id = EXCLUDED.appareil_id",
            id,
            ctx.ecole_id.0,
            code,
            libelle.as_str(),
            f.categorie.as_str(),
            f.gravite.as_str(),
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(Enregistre {
            id: TypeFauteId(id),
            remis,
        })
    })
    .await
}

/// Change le nom, le genre ou la gravité ; les incidents déjà notés suivent.
pub async fn modifier_faute(
    pool: &PgPool,
    ctx: &Contexte,
    id: TypeFauteId,
    version: i64,
    f: &FicheFaute,
) -> Result<(), Erreur> {
    let libelle = Texte::nouveau("libellé", &f.libelle)?;
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(PARAMETRER)?;
        let deja = fautes_declarees(&mut tx, ctx).await?;
        if !deja.iter().any(|n| n.id == id.0) {
            return Err(Erreur::Introuvable { entite: "faute" });
        }
        chercher_nom(&deja, &libelle, Some(id.0), FAUTE)?;
        let n = sqlx::query!(
            "UPDATE type_faute SET libelle = $4, categorie = $5, gravite = $6,
                                   modifie_par = $7, appareil_id = $8
              WHERE id = $1 AND ecole_id = $2 AND version = $3 AND actif AND deleted_at IS NULL",
            id.0,
            ctx.ecole_id.0,
            version,
            libelle.as_str(),
            f.categorie.as_str(),
            f.gravite.as_str(),
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?
        .rows_affected();
        if n == 0 {
            return Err(Erreur::modifiee_entre_temps());
        }
        tx.commit().await?;
        Ok(())
    })
    .await
}

/// Retire une faute (`actif` faux) ou la remet ; ce qui a été noté reste. Rend son nom.
pub async fn activer_faute(
    pool: &PgPool,
    ctx: &Contexte,
    id: TypeFauteId,
    version: i64,
    actif: bool,
) -> Result<String, Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(PARAMETRER)?;
        let deja = fautes_declarees(&mut tx, ctx).await?;
        let nom = nom_a_activer(&deja, id.0, actif, FAUTE)?;
        let n = sqlx::query!(
            "UPDATE type_faute SET actif = $4, modifie_par = $5, appareil_id = $6
              WHERE id = $1 AND ecole_id = $2 AND version = $3 AND deleted_at IS NULL",
            id.0,
            ctx.ecole_id.0,
            version,
            actif,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?
        .rows_affected();
        if n == 0 {
            return Err(Erreur::modifiee_entre_temps());
        }
        tx.commit().await?;
        Ok(nom)
    })
    .await
}

/// Le nom de ce qu'on retire ou remet ; remis, il ne double pas un nom actif.
fn nom_a_activer(
    deja: &[Nomme],
    id: Uuid,
    actif: bool,
    refus: &'static str,
) -> Result<String, Erreur> {
    let n = deja
        .iter()
        .find(|n| n.id == id)
        .ok_or(Erreur::Introuvable { entite: "type" })?;
    if actif {
        let nom = Texte::nouveau("libellé", &n.libelle)?;
        chercher_nom(deja, &nom, Some(id), refus)?;
    }
    Ok(n.libelle.clone())
}

// --- Sanctions (D115, D120) -------------------------------------------------------------------------

/// La durée n'a de sens que pour une exclusion temporaire ; ailleurs elle est oubliée.
fn duree(f: &FicheSanction) -> Result<Option<i16>, Erreur> {
    if f.nature != NatureSanction::ExclusionTemporaire {
        return Ok(None);
    }
    match f.duree_max_jours {
        None => Ok(None),
        Some(n @ 1..=100) => Ok(Some(n as i16)),
        Some(_) => Err(Erreur::validation(
            "DUREE_INCOHERENTE",
            "La durée se compte en jours de cours, de 1 à 100. Laisser vide : aucune limite.",
        )),
    }
}

/// D115 : la nature fixe le niveau, donc qui prononce ; employée, elle ne change plus.
async fn verifier_nature(
    cx: &mut PgConnection,
    id: Uuid,
    nature: NatureSanction,
) -> Result<(), Erreur> {
    let employee = sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM type_sanction t JOIN sanction s ON s.type_sanction_id = t.id
                           WHERE t.id = $1 AND t.nature <> $2) AS "oui!""#,
        id,
        nature.as_str()
    )
    .fetch_one(&mut *cx)
    .await?;
    if employee {
        return Err(Erreur::metier(
            "NATURE_EMPLOYEE",
            "Des sanctions portent déjà ce nom : son genre ne change plus. Choisir un autre nom.",
        ));
    }
    Ok(())
}

pub async fn ajouter_sanction(
    pool: &PgPool,
    ctx: &Contexte,
    f: &FicheSanction,
) -> Result<Enregistre<TypeSanctionId>, Erreur> {
    let libelle = Texte::nouveau("libellé", &f.libelle)?;
    let duree = duree(f)?;
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(PARAMETRER)?;
        let deja = sanctions_declarees(&mut tx, ctx).await?;
        let (id, code, remis) = place(&deja, &libelle, "SANCTION", SANCTION)?;
        verifier_nature(&mut tx, id, f.nature).await?;
        sqlx::query!(
            "INSERT INTO type_sanction (id, ecole_id, code, libelle, nature, duree_max_jours,
                                        visible_portail, modifie_par, appareil_id)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
             ON CONFLICT (id) DO UPDATE SET libelle = EXCLUDED.libelle, nature = EXCLUDED.nature,
                    duree_max_jours = EXCLUDED.duree_max_jours,
                    visible_portail = EXCLUDED.visible_portail, actif = true,
                    modifie_par = EXCLUDED.modifie_par, appareil_id = EXCLUDED.appareil_id",
            id,
            ctx.ecole_id.0,
            code,
            libelle.as_str(),
            f.nature.as_str(),
            duree,
            f.visible,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(Enregistre {
            id: TypeSanctionId(id),
            remis,
        })
    })
    .await
}

/// Change une sanction. Celles déjà prononcées gardent ce que la famille en voit (D-099).
pub async fn modifier_sanction(
    pool: &PgPool,
    ctx: &Contexte,
    id: TypeSanctionId,
    version: i64,
    f: &FicheSanction,
) -> Result<(), Erreur> {
    let libelle = Texte::nouveau("libellé", &f.libelle)?;
    let duree = duree(f)?;
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(PARAMETRER)?;
        let deja = sanctions_declarees(&mut tx, ctx).await?;
        if !deja.iter().any(|n| n.id == id.0) {
            return Err(Erreur::Introuvable { entite: "sanction" });
        }
        chercher_nom(&deja, &libelle, Some(id.0), SANCTION)?;
        verifier_nature(&mut tx, id.0, f.nature).await?;
        let n = sqlx::query!(
            "UPDATE type_sanction SET libelle = $4, nature = $5, duree_max_jours = $6,
                                      visible_portail = $7, modifie_par = $8, appareil_id = $9
              WHERE id = $1 AND ecole_id = $2 AND version = $3 AND actif AND deleted_at IS NULL",
            id.0,
            ctx.ecole_id.0,
            version,
            libelle.as_str(),
            f.nature.as_str(),
            duree,
            f.visible,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?
        .rows_affected();
        if n == 0 {
            return Err(Erreur::modifiee_entre_temps());
        }
        tx.commit().await?;
        Ok(())
    })
    .await
}

pub async fn activer_sanction(
    pool: &PgPool,
    ctx: &Contexte,
    id: TypeSanctionId,
    version: i64,
    actif: bool,
) -> Result<String, Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(PARAMETRER)?;
        let deja = sanctions_declarees(&mut tx, ctx).await?;
        let nom = nom_a_activer(&deja, id.0, actif, SANCTION)?;
        let n = sqlx::query!(
            "UPDATE type_sanction SET actif = $4, modifie_par = $5, appareil_id = $6
              WHERE id = $1 AND ecole_id = $2 AND version = $3 AND deleted_at IS NULL",
            id.0,
            ctx.ecole_id.0,
            version,
            actif,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?
        .rows_affected();
        if n == 0 {
            return Err(Erreur::modifiee_entre_temps());
        }
        tx.commit().await?;
        Ok(nom)
    })
    .await
}

// --- La liste proposée (D-042, point 10) --------------------------------------------------------------

/// Les types proposés à prendre : ceux du même code reviennent s'ils avaient été retirés, sous le
/// nom que l'école leur avait donné. Rien si l'école a déjà les siens.
fn a_prendre<T>(
    deja: &[Nomme],
    proposes: Vec<T>,
    lire: impl Fn(&T) -> (&'static str, &'static str),
) -> Vec<(Option<&Nomme>, T)> {
    if deja.iter().any(|n| n.actif) {
        return Vec::new();
    }
    proposes
        .into_iter()
        .map(|p| {
            let (code, nom) = lire(&p);
            let cle = cle_de_comparaison(nom);
            let ancien = deja
                .iter()
                .find(|n| n.code == code)
                .or_else(|| deja.iter().find(|n| cle_de_comparaison(&n.libelle) == cle));
            (ancien, p)
        })
        .collect()
}

pub(super) async fn prendre_fautes(cx: &mut PgConnection, ctx: &Contexte) -> Result<u64, Erreur> {
    let deja = fautes_declarees(cx, ctx).await?;
    let mut n = 0;
    let mut remis: Vec<Uuid> = Vec::new();
    for (ancien, (code, libelle, categorie, gravite)) in
        a_prendre(&deja, fautes_proposees(), |p| (p.0, p.1))
    {
        if let Some(a) = ancien {
            remis.push(a.id);
            continue;
        }
        n += sqlx::query!(
            "INSERT INTO type_faute (id, ecole_id, code, libelle, categorie, gravite,
                                     modifie_par, appareil_id)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
            Uuid::now_v7(),
            ctx.ecole_id.0,
            code,
            libelle,
            categorie.as_str(),
            gravite.as_str(),
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *cx)
        .await?
        .rows_affected();
    }
    n += sqlx::query!(
        "UPDATE type_faute SET actif = true, modifie_par = $2, appareil_id = $3 WHERE id = ANY($1)",
        &remis,
        ctx.utilisateur_id.0,
        ctx.appareil_id.0
    )
    .execute(&mut *cx)
    .await?
    .rows_affected();
    Ok(n)
}

pub(super) async fn prendre_sanctions(
    cx: &mut PgConnection,
    ctx: &Contexte,
) -> Result<u64, Erreur> {
    let deja = sanctions_declarees(cx, ctx).await?;
    let mut n = 0;
    let mut remis: Vec<Uuid> = Vec::new();
    for (ancien, (code, libelle, nature, duree)) in
        a_prendre(&deja, sanctions_proposees(), |p| (p.0, p.1))
    {
        if let Some(a) = ancien {
            remis.push(a.id);
            continue;
        }
        n += sqlx::query!(
            "INSERT INTO type_sanction (id, ecole_id, code, libelle, nature, duree_max_jours,
                                        visible_portail, modifie_par, appareil_id)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
            Uuid::now_v7(),
            ctx.ecole_id.0,
            code,
            libelle,
            nature.as_str(),
            duree,
            nature.visible_par_defaut(),
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *cx)
        .await?
        .rows_affected();
    }
    n += sqlx::query!(
        "UPDATE type_sanction SET actif = true, modifie_par = $2, appareil_id = $3 WHERE id = ANY($1)",
        &remis,
        ctx.utilisateur_id.0,
        ctx.appareil_id.0
    )
    .execute(&mut *cx)
    .await?
    .rows_affected();
    Ok(n)
}

/// Prend la liste proposée des fautes, ou celle des sanctions. Rend le nombre pris ; zéro si
/// l'école a déjà les siennes.
pub async fn prendre_proposes(
    pool: &PgPool,
    ctx: &Contexte,
    sanctions: bool,
) -> Result<u64, Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(PARAMETRER)?;
        let n = if sanctions {
            prendre_sanctions(&mut tx, ctx).await?
        } else {
            prendre_fautes(&mut tx, ctx).await?
        };
        tx.commit().await?;
        Ok(n)
    })
    .await
}
