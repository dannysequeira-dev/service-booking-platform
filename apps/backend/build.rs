// Re-embed migrations (sqlx::migrate!) when files are added or changed.
fn main() {
    println!("cargo:rerun-if-changed=migrations");
}
