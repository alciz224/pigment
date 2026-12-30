//! La base de l'école d'accueil, pour les transferts : deux serveurs d'école qui ne se voient pas.

use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;

use super::{executer, id};

/// Une seconde base d'école, à côté de celle du test : supprimée par `fermer`.
pub struct Accueil {
    pub pool: PgPool,
    nom: String,
    admin: PgPool,
}

impl Accueil {
    pub async fn ouvrir(voisine: &PgPool) -> Accueil {
        let nom = format!("_sqlx_test_annexe_{}", id().simple());
        executer(voisine, &format!("CREATE DATABASE {nom}")).await;
        let options = voisine.connect_options().as_ref().clone().database(&nom);
        let pool = PgPoolOptions::new()
            .max_connections(6)
            .connect_with(options)
            .await
            .expect("connexion à la base d'accueil");
        Accueil {
            pool,
            nom,
            admin: voisine.clone(),
        }
    }

    /// Le nettoyage automatique de PostgreSQL (compte superutilisateur) peut être connecté un
    /// instant à la base : le rôle de test ne peut pas le couper, on réessaie (E-070).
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
