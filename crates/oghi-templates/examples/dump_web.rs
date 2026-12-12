//! Dumps the web-parity bundle for ADR-45: the canonical sample project
//! (`oghi_templates::fixtures::sample_project`) and identity cases resolved
//! by the Rust `palette` module. The web preview runtime renders the SAME
//! fixture and MUST reproduce the SAME identity values — enforced by
//! `web/scripts/preview-parity.mjs`.
//!
//! Run: `cargo run --example dump_web > web/src/data/web-parity.generated.json`

use serde_json::json;

fn main() {
    let project = oghi_templates::fixtures::sample_project();
    let mut identity_cases = Vec::new();
    let mut case = |name: &str, theme: &str, brand: serde_json::Value| {
        identity_cases.push(json!({ "name": name, "theme": theme, "brand": brand }));
    };
    for palette in oghi_templates::palette::PALETTE_NAMES {
        for theme in ["dark", "light"] {
            case(
                &format!("{palette}-{theme}"),
                theme,
                json!({ "palette": palette }),
            );
        }
    }
    // Explicit seed overrides — the studio control surface.
    case(
        "seed-primary-dark",
        "dark",
        json!({ "palette": "cobalt", "primary": "#22d3ee" }),
    );
    case(
        "seed-pair-light",
        "light",
        json!({ "palette": "ember", "primary": "#ff5f57", "accent": "#febc2e" }),
    );
    case(
        "seed-neutral-dark",
        "dark",
        json!({ "background": "#050505", "text": "#f5f5f4" }),
    );

    let mut expect = Vec::new();
    for entry in &identity_cases {
        let identity = oghi_templates::palette::resolve_identity_full(
            entry["brand"].get("palette").and_then(|v| v.as_str()),
            oghi_templates::palette::SeedOverrides {
                primary: entry["brand"].get("primary").and_then(|v| v.as_str()),
                accent2: entry["brand"].get("accent").and_then(|v| v.as_str()),
                background: entry["brand"].get("background").and_then(|v| v.as_str()),
                text: entry["brand"].get("text").and_then(|v| v.as_str()),
            },
            entry["theme"].as_str().unwrap_or("dark"),
        )
        .expect("fixture identity resolves");
        expect.push(json!({
            "name": entry["name"],
            "theme": entry["theme"],
            "brand": entry["brand"],
            "expect": identity,
        }));
    }

    let bundle = json!({
        "project": project,
        "identity_cases": expect,
    });
    println!("{}", serde_json::to_string(&bundle).expect("serialize"));
}
