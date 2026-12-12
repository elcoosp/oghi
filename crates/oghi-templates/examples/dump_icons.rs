//! Dumps the curated brand-icon table as JSON for the web preview runtime
//! (ADR-45). Run: `cargo run --example dump_icons > icons.json`
fn main() {
    let table = oghi_templates::icons::brand_icon_table();
    println!("{}", serde_json::to_string(&table).expect("serialize"));
}
