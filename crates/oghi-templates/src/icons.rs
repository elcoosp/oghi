//! Brand icon system (ADR-34) — official SVG logos for registries, languages
//! and ecosystems, rendered natively by takumi's `svg-backend`.
//!
//! Data source: [Simple Icons] path data shipped via the `icondata_si` crate
//! (CC0-licensed icons, MIT-licensed crate code). Every entry pairs a brand
//! slug with its *official* brand hex so glyphs can be contrast-corrected per
//! theme without ever inventing a color: when a brand hue is unreadable on the
//! canvas (Rec.601 luma, same formula as `palette`), the glyph falls back to
//! the theme ink — the same neutral tokens every other component uses.
//!
//! Rendering contract: [`icon_svg`] emits a self-contained inline `<svg>`
//! string. `takumi-html` serializes inline `<svg>` elements into an image
//! node (`ImageSourceInput::Buffer`), so no network fetch, no rasterization
//! step, no font dependency — deterministic bytes for any given input.
//!
//! Unknown names resolve to `None`; callers (see `ui.brand_icon`) fall back
//! to the deterministic hash monogram, so every template degrades cleanly.
//!
//! [Simple Icons]: https://simpleicons.org

use crate::parse_hex_rgb;
use icondata_core::IconData;

/// Canvas + ink neutrals — mirror `_shared/tokens.css` (theme-owned system
/// tokens, part of the ADR-33 neutral allowlist, not brand hues).
const CANVAS_DARK_LUMA: f64 = 0.049_98; // #0b0d10
const CANVAS_LIGHT_LUMA: f64 = 0.969_07; // #f7f7f8
const INK_DARK: &str = "#f3f4f6"; // --fg on dark
const INK_LIGHT: &str = "#141419"; // --fg on light
/// Minimum Rec.601 luma gap between glyph and canvas before we swap to ink.
const MIN_CONTRAST_GAP: f64 = 0.30;

/// One curated brand: slug, official hex, and the `icondata_si` static
/// (compile-time verified — a renamed/removed const breaks the build).
pub struct BrandIcon {
    /// Canonical slug (`"rust"`, `"react"`) — also the `aria-label`.
    pub slug: &'static str,
    /// Official brand hex, bare lowercase (`"000000"`) per Simple Icons.
    pub hex: &'static str,
    /// Simple Icons path data (24×24 viewBox, one or more `<path>`s).
    pub icon: &'static IconData,
}

macro_rules! brands {
    ($( $slug:literal => ($const:ident, $hex:literal) ),* $(,)?) => {
        /// The curated table. Order is irrelevant — lookups are by slug.
        static BRANDS: &[BrandIcon] = &[
            $( BrandIcon { slug: $slug, hex: $hex, icon: &icondata_si::$const } ),*
        ];
    };
}

brands! {
    // ── package registries ──────────────────────────────────────────────
    "rust" => (SiRust, "000000"),            // cargo / crates.io ecosystem
    "npm" => (SiNpm, "cb3837"),
    "python" => (SiPython, "3776ab"),
    "pypi" => (SiPypi, "3775a9"),
    "rubygems" => (SiRubygems, "e9573f"),
    "ruby" => (SiRuby, "cc342d"),
    "nuget" => (SiNuget, "004880"),
    "elixir" => (SiElixir, "4b275f"),        // hex.pm ecosystem logo
    "packagist" => (SiPackagist, "f28d1a"),
    "composer" => (SiComposer, "885630"),
    "apachemaven" => (SiApachemaven, "c71a36"),
    "deno" => (SiDeno, "70ffaf"),
    "jsr" => (SiJsr, "f7df1e"),
    "docker" => (SiDocker, "2496ed"),
    "homebrew" => (SiHomebrew, "fbb040"),
    "go" => (SiGo, "00add8"),
    "github" => (SiGithub, "181717"),
    "git" => (SiGit, "f05032"),
    // ── languages ────────────────────────────────────────────────────────
    "typescript" => (SiTypescript, "3178c6"),
    "javascript" => (SiJavascript, "f7df1e"),
    "c" => (SiC, "a8b9cc"),
    "cplusplus" => (SiCplusplus, "00599c"),
    "kotlin" => (SiKotlin, "7f52ff"),
    "swift" => (SiSwift, "f05138"),
    "dart" => (SiDart, "0175c2"),
    "zig" => (SiZig, "f7a41d"),
    "haskell" => (SiHaskell, "5d4f85"),
    "scala" => (SiScala, "dc322f"),
    "lua" => (SiLua, "2c2d72"),
    "perl" => (SiPerl, "39457e"),
    "clojure" => (SiClojure, "5881d8"),
    "erlang" => (SiErlang, "a90533"),
    "ocaml" => (SiOcaml, "ec6813"),
    "openjdk" => (SiOpenjdk, "ffffff"),
    // ── ecosystems & tools (dependency strips, future components) ───────
    "react" => (SiReact, "61dafb"),
    "vuedotjs" => (SiVuedotjs, "4fc08d"),
    "angular" => (SiAngular, "dd0031"),
    "svelte" => (SiSvelte, "f7381c"),
    "nextdotjs" => (SiNextdotjs, "000000"),
    "astro" => (SiAstro, "bc52ee"),
    "tailwindcss" => (SiTailwindcss, "06b6d4"),
    "vite" => (SiVite, "646cff"),
    "bun" => (SiBun, "fbf0df"),
    "express" => (SiExpress, "000000"),
    "fastify" => (SiFastify, "000000"),
    "nestjs" => (SiNestjs, "e0234e"),
    "redux" => (SiRedux, "764abc"),
    "graphql" => (SiGraphql, "e10098"),
    "prisma" => (SiPrisma, "2d3748"),
    "postgresql" => (SiPostgresql, "4169e1"),
    "redis" => (SiRedis, "ff4438"),
    "nginx" => (SiNginx, "009639"),
    "grafana" => (SiGrafana, "f46800"),
    "linux" => (SiLinux, "fcc624"),
    "flask" => (SiFlask, "000000"),
    "django" => (SiDjango, "092e20"),
    "symfony" => (SiSymfony, "000000"),
    "laravel" => (SiLaravel, "ff2d20"),
}

/// Alias table: the strings users and templates actually produce — language
/// display names (`"Rust"`, `"C++"`), registry route keys (`"crates"`,
/// `"brew"`, `"gems"`), and common shorthands — mapped onto canonical slugs.
/// Keys not listed here (VS Code and C# have no Simple Icons logo) fall
/// through to the monogram.
static ALIASES: &[(&str, &str)] = &[
    // registry route keys (ui.registry_key contract, mirrors install_command)
    ("cargo", "rust"),
    ("crates", "rust"),
    ("cratesio", "rust"),
    ("pip", "pypi"),
    ("gems", "rubygems"),
    ("dotnet", "nuget"),
    (".net", "nuget"),
    ("hex", "elixir"),
    ("hexpm", "elixir"),
    ("maven", "apachemaven"),
    ("brew", "homebrew"),
    ("golang", "go"),
    // language display names & shorthands
    ("c++", "cplusplus"),
    ("cpp", "cplusplus"),
    ("js", "javascript"),
    ("ts", "typescript"),
    ("java", "openjdk"),
    ("jvm", "openjdk"),
    ("python3", "python"),
    // common image shorthand (docker demos)
    ("postgres", "postgresql"),
];

/// Resolves a name (slug, alias, language, registry key) to its brand icon.
/// Normalization: trim + lowercase. Unknown names return `None`.
#[must_use]
pub fn lookup(name: &str) -> Option<&'static BrandIcon> {
    let key = name.trim().to_lowercase();
    if key.is_empty() {
        return None;
    }
    let slug = if BRANDS.iter().any(|b| b.slug == key) {
        key
    } else {
        ALIASES.iter().find(|(a, _)| *a == key)?.1.to_string()
    };
    BRANDS.iter().find(|b| b.slug == slug)
}

/// Rec.601 luma of a `#rrggbb` color (same formula as `palette`), or `None`
/// for unparseable input.
fn luma(hex: &str) -> Option<f64> {
    let (r, g, b) = parse_hex_rgb(hex)?;
    Some((0.299 * f64::from(r) + 0.587 * f64::from(g) + 0.114 * f64::from(b)) / 255.0)
}

/// Contrast-corrected glyph color: the official brand hex when it reads on
/// the theme canvas, else the theme ink (never a fabricated hue).
fn readable_fill(hex: &str, dark: bool) -> String {
    let Some(l) = luma(hex) else {
        return if dark { INK_DARK } else { INK_LIGHT }.to_owned();
    };
    let bg = if dark {
        CANVAS_DARK_LUMA
    } else {
        CANVAS_LIGHT_LUMA
    };
    if (l - bg).abs() < MIN_CONTRAST_GAP {
        if dark { INK_DARK } else { INK_LIGHT }.to_owned()
    } else {
        format!("#{hex}")
    }
}

/// Emits the inline `<svg>` markup for a brand icon at `size` px, or `None`
/// when the name resolves to no known brand. The fill is the official brand
/// hex contrast-corrected for the active theme; output is deterministic.
/// The fill is stamped on the root element *and* every `<path>` (usvg
/// inherits root fills, but per-path attributes remove any parser doubt).
#[must_use]
pub fn icon_svg(name: &str, size: u32, dark: bool) -> Option<String> {
    let brand = lookup(name)?;
    let fill = readable_fill(brand.hex, dark);
    let view_box = brand.icon.view_box.unwrap_or("0 0 24 24");
    let paths = brand
        .icon
        .data
        .replace("<path ", &format!("<path fill=\"{fill}\" "));
    Some(format!(
        "<svg width=\"{size}\" height=\"{size}\" viewBox=\"{view_box}\" \
         fill=\"{fill}\" xmlns=\"http://www.w3.org/2000/svg\" role=\"img\" \
         aria-label=\"{}\">{paths}</svg>",
        brand.slug
    ))
}

/// Registers the `icon_svg(name, size, dark)` global on a `MiniJinja`
/// environment — called by the render pipeline so every template (and any
/// user HTML in the playground) can stamp brand logos. Unknown names yield
/// an empty string, which is falsy in Jinja conditionals.
pub fn apply_icon_globals(env: &mut minijinja::Environment<'_>) {
    env.add_global(
        "icon_svg",
        minijinja::Value::from_function(|name: String, size: u32, dark: bool| -> String {
            let size = size.clamp(8, 512);
            icon_svg(&name, size, dark).unwrap_or_default()
        }),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brands_table_is_well_formed() {
        assert!(BRANDS.len() >= 50, "curated set should stay substantial");
        let mut seen = std::collections::HashSet::new();
        for b in BRANDS {
            // Side effect kept OUT of the assert! condition: this toolchain
            // mis-detects a duplicate when the insert runs inside the macro
            // (three cold reproductions). Split form is logically identical.
            let inserted = seen.insert(b.slug);
            assert!(inserted, "duplicate slug {}", b.slug);
            assert_eq!(b.slug, b.slug.to_lowercase(), "slug must be lowercase");
            assert!(
                b.hex.len() == 6 && b.hex.chars().all(|c| c.is_ascii_hexdigit()),
                "hex must be bare 6-digit lowercase, got {}",
                b.hex
            );
            assert!(b.icon.data.contains("<path"), "missing path {}", b.slug);
        }
    }

    #[test]
    fn registry_keys_resolve() {
        // Every key `ui.registry_key` can emit (vscode has no logo by design).
        for key in [
            "docker",
            "brew",
            "go",
            "rubygems",
            "nuget",
            "hex",
            "packagist",
            "maven",
            "deno",
            "npm",
            "crates",
            "pypi",
            "github",
        ] {
            assert!(lookup(key).is_some(), "registry key `{key}` unresolved");
        }
    }

    #[test]
    fn aliases_resolve_to_expected_slugs() {
        for (name, slug) in [
            ("Rust", "rust"),
            ("cargo", "rust"),
            ("C++", "cplusplus"),
            ("golang", "go"),
            ("Go", "go"),
            ("brew", "homebrew"),
            ("hex", "elixir"),
            ("gems", "rubygems"),
            ("TypeScript", "typescript"),
            ("Java", "openjdk"),
            ("dotnet", "nuget"),
            ("JSR", "jsr"),
        ] {
            assert_eq!(lookup(name).map(|b| b.slug), Some(slug), "alias {name}");
        }
    }

    #[test]
    fn unknown_names_return_none() {
        for name in ["", "   ", "vscode", "visual studio code", "not-a-brand"] {
            assert!(lookup(name).is_none(), "`{name}` should not resolve");
        }
    }

    #[test]
    fn icon_svg_shape_and_determinism() {
        let svg = icon_svg("go", 44, true).expect("go resolves");
        assert!(svg.contains("viewBox=\"0 0 24 24\""));
        assert!(svg.contains("<path fill=\"#00add8\""));
        assert!(svg.contains("xmlns=\"http://www.w3.org/2000/svg\""));
        assert_eq!(svg, icon_svg("go", 44, true).expect("deterministic"));
        assert!(icon_svg("not-a-brand", 44, true).is_none());
    }

    #[test]
    fn contrast_swaps_unreadable_brand_hues_to_theme_ink() {
        // Rust's logo is pure black: invisible on the dark canvas → ink.
        let dark = icon_svg("rust", 24, true).expect("rust");
        assert!(dark.contains(&format!("fill=\"{INK_DARK}\"")), "{dark}");
        // …and fine on light, where it keeps the official hue.
        let light = icon_svg("rust", 24, false).expect("rust");
        assert!(light.contains("fill=\"#000000\""), "{light}");
        // JavaScript's yellow washes out on light → ink; pops on dark.
        let js_light = icon_svg("javascript", 24, false).expect("js");
        assert!(
            js_light.contains(&format!("fill=\"{INK_LIGHT}\"")),
            "{js_light}"
        );
        let js_dark = icon_svg("javascript", 24, true).expect("js");
        assert!(js_dark.contains("fill=\"#f7df1e\""), "{js_dark}");
    }

    #[test]
    fn luma_matches_palette_formula() {
        let (r, g, b) = parse_hex_rgb("#0b0d10").expect("canvas dark");
        let l = (0.299 * f64::from(r) + 0.587 * f64::from(g) + 0.114 * f64::from(b)) / 255.0;
        assert!((l - CANVAS_DARK_LUMA).abs() < 1e-3);
        let (r, g, b) = parse_hex_rgb("#f7f7f8").expect("canvas light");
        let l = (0.299 * f64::from(r) + 0.587 * f64::from(g) + 0.114 * f64::from(b)) / 255.0;
        assert!((l - CANVAS_LIGHT_LUMA).abs() < 1e-3);
    }
}
