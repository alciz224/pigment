//! Plusieurs bases dans un test : celle de l'école (fournie par `sqlx::test`), et à côté, sur
//! le même serveur, le cloud ou une machine neuve. Supprimées par `fermer`.
#![allow(dead_code)]

use coeur::base::Serveur;
use coeur::portee::{Portee, Presence, TABLES};
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;

use super::commun::{self, executer, id};

/// Une base créée à côté de celle du test.
pub struct Base {
    pub pool: PgPool,
    nom: String,
    admin: PgPool,
}

/// La base du cloud.
pub type Cloud = Base;

impl Base {
    async fn creer(voisine: &PgPool, serveur: Serveur) -> Base {
        // Le préfixe des bases de sqlx::test : une base oubliée par un test en échec est
        // ramassée avec les autres.
        let nom = format!("_sqlx_test_annexe_{}", id().simple());
        executer(voisine, &format!("CREATE DATABASE {nom}")).await;
        let options = voisine.connect_options().as_ref().clone().database(&nom);
        let pool = PgPoolOptions::new()
            .max_connections(6)
            .connect_with(options)
            .await
            .expect("connexion à la base annexe");
        commun::migrer(&pool, serveur).await;
        Base {
            pool,
            nom,
            admin: voisine.clone(),
        }
    }

    /// Le cloud, migré, avec ses référentiels.
    pub async fn ouvrir(voisine: &PgPool) -> Cloud {
        let cloud = Base::creer(voisine, Serveur::Cloud).await;
        let mut cx = cloud.pool.acquire().await.expect("connexion");
        coeur::referentiels::charger_embarques(&mut cx)
            .await
            .expect("référentiels du cloud");
        drop(cx);
        cloud
    }

    /// Une machine d'école neuve : migrée, rien d'autre.
    pub async fn vierge(voisine: &PgPool) -> Base {
        Base::creer(voisine, Serveur::Ecole).await
    }

    /// Une base vide (non migrée) : pour une école installée par `commun::installer`.
    pub async fn vide(voisine: &PgPool) -> Base {
        let nom = format!("_sqlx_test_annexe_{}", id().simple());
        executer(voisine, &format!("CREATE DATABASE {nom}")).await;
        let options = voisine.connect_options().as_ref().clone().database(&nom);
        let pool = PgPoolOptions::new()
            .max_connections(6)
            .connect_with(options)
            .await
            .expect("connexion à la base annexe");
        Base {
            pool,
            nom,
            admin: voisine.clone(),
        }
    }

    /// Un nettoyage automatique de PostgreSQL (autovacuum, compte superutilisateur) peut être
    /// connecté un instant à la base : le rôle de test ne peut pas le couper, on réessaie
    /// (E-070).
    pub async fn fermer(self) {
        self.pool.close().await;
        let sql = format!("DROP DATABASE {} WITH (FORCE)", self.nom);
        for essai in 1..=10 {
            match sqlx::query(sqlx::AssertSqlSafe(sql.clone()))
                .execute(&self.admin)
                .await
            {
                Ok(_) => return,
                Err(e)
                    if essai < 10 && e.to_string().contains("permission denied to terminate") =>
                {
                    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
                }
                Err(e) => panic!("{sql} : {e}"),
            }
        }
    }
}

/// Les tables qui montent de l'école et existent des deux côtés.
pub fn montantes() -> impl Iterator<Item = &'static str> {
    TABLES
        .iter()
        .filter(|t| {
            matches!(
                t.portee,
                Portee::Ecole | Portee::EcoleAnnee | Portee::Globale
            ) && t.presence == Presence::Partout
                && !coeur::portee::ecrite_au_cloud(t.nom)
        })
        .map(|t| t.nom)
}

pub async fn contenu(pool: &PgPool, table: &str) -> String {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT coalesce(jsonb_agg(to_jsonb(t) ORDER BY to_jsonb(t)::text), '[]')::text FROM \"{table}\" t"
    )))
    .fetch_one(pool)
    .await
    .unwrap_or_else(|e| panic!("{table} : {e}"))
}

/// Toutes les tables montantes sont identiques, ligne pour ligne et colonne pour colonne.
pub async fn identiques(a: &PgPool, b: &PgPool) {
    identiques_sauf(a, b, &[]).await;
}

pub async fn identiques_sauf(a: &PgPool, b: &PgPool, sauf: &[&str]) {
    for t in montantes().filter(|t| !sauf.contains(t)) {
        assert_eq!(
            contenu(a, t).await,
            contenu(b, t).await,
            "la table {t} diffère"
        );
    }
}
