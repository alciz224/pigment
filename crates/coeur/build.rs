// Les migrations sont intégrées au binaire à la compilation (`sqlx::migrate!`) : une migration
// ajoutée sans autre changement du crate doit quand même le faire recompiler (E-096).
fn main() {
    println!("cargo:rerun-if-changed=../../migrations");
}
