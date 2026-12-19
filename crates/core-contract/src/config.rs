//! Parser for repository-level `deslop.toml` settings backed by `toml` + `serde`.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use serde::Deserialize;

use crate::custom_rule::{RawCustomRule, parse_custom_rules};
use crate::types::{DefaultFeaturesMode, Lang, RepoConfig, RustFeatureSelection};

const ALLOWED_KEYS: &str = "languages, max_prod_file_lines, max_prod_file_lines_by_lang, layer_order, crate_order, ts_layer_order, ts_tla_specs, exclude_dirs, disabled_rules, wire_dto_types, wire_client_dirs, rust_features, rust_all_features, rust_no_default_features, custom_rules";

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
struct RawRepoConfig {
    languages: Vec<String>,
    max_prod_file_lines: Option<usize>,
    max_prod_file_lines_by_lang: BTreeMap<String, usize>,
    layer_order: Vec<String>,
    crate_order: Vec<String>,
    ts_layer_order: Vec<String>,
    ts_tla_specs: Vec<String>,
    exclude_dirs: Vec<String>,
    disabled_rules: Vec<String>,
    wire_dto_types: Vec<String>,
    wire_client_dirs: Vec<String>,
    rust_features: Vec<String>,
    rust_all_features: bool,
    rust_no_default_features: bool,
    custom_rules: Vec<RawCustomRule>,
}

/// Loads `<root>/deslop.toml` if present, falling back to `RepoConfig::default()` if absent.
///
/// # Errors
/// Returns a self-explanatory message if `deslop.toml` exists but contains invalid syntax or unknown fields.
pub fn load_repo_config(root: &Path) -> Result<RepoConfig, String> {
    let path = root.join("deslop.toml");
    if !path.is_file() {
        return Ok(RepoConfig::default());
    }
    let content = fs::read_to_string(&path).map_err(|err| {
        format!(
            "Could not read '{}': {err}. Fix file permissions or check the path.",
            path.display()
        )
    })?;
    parse_repo_config(&content)
}

/// Parses `deslop.toml` source text into `RepoConfig`.
///
/// # Errors
/// Reports the syntax or field error alongside the allowed configuration keys.
pub(crate) fn parse_repo_config(raw: &str) -> Result<RepoConfig, String> {
    let mut parsed: RawRepoConfig = toml::from_str(raw)
        .map_err(|err| format!("Invalid deslop.toml: {err}. Allowed keys: {ALLOWED_KEYS}."))?;

    let mut cfg = RepoConfig::default();
    cfg.languages = parse_languages(&parsed.languages)?;
    cfg.max_prod_file_lines =
        validate_max_lines(parsed.max_prod_file_lines, cfg.max_prod_file_lines)?;
    cfg.max_prod_file_lines_by_lang = parse_max_lines_by_lang(&parsed.max_prod_file_lines_by_lang)?;
    cfg.layer_order = std::mem::take(&mut parsed.layer_order);
    cfg.crate_order = std::mem::take(&mut parsed.crate_order);
    cfg.ts_layer_order = std::mem::take(&mut parsed.ts_layer_order);
    cfg.ts_tla_specs = std::mem::take(&mut parsed.ts_tla_specs);
    cfg.exclude_dirs = std::mem::take(&mut parsed.exclude_dirs);
    cfg.disabled_rules = std::mem::take(&mut parsed.disabled_rules);
    cfg.wire_dto_types = std::mem::take(&mut parsed.wire_dto_types);
    cfg.wire_client_dirs = std::mem::take(&mut parsed.wire_client_dirs);
    cfg.rust_feature_selection = build_feature_selection(&mut parsed)?;
    cfg.custom_rules = parse_custom_rules(std::mem::take(&mut parsed.custom_rules))?;

    Ok(cfg)
}

fn parse_languages(items: &[String]) -> Result<Vec<Lang>, String> {
    let mut out = Vec::new();
    for item in items {
        let lang = Lang::parse(item).ok_or_else(|| {
            format!(
                "Invalid deslop.toml: unknown language '{item}'. Supported values are rust, go, typescript."
            )
        })?;
        if !out.contains(&lang) {
            out.push(lang);
        }
    }
    Ok(out)
}

fn validate_max_lines(explicit: Option<usize>, default_val: usize) -> Result<usize, String> {
    let Some(limit) = explicit else {
        return Ok(default_val);
    };
    if limit == 0 {
        return Err("Invalid deslop.toml: `max_prod_file_lines` must be at least 1.".to_string());
    }
    Ok(limit)
}

fn parse_max_lines_by_lang(raw: &BTreeMap<String, usize>) -> Result<BTreeMap<Lang, usize>, String> {
    let mut out = BTreeMap::new();
    for (lang_key, &limit) in raw {
        let lang = Lang::parse(lang_key).ok_or_else(|| {
            format!(
                "Invalid deslop.toml: unknown language '{lang_key}' in `max_prod_file_lines_by_lang`. Supported values are rust, go, typescript."
            )
        })?;
        if limit == 0 {
            return Err(format!(
                "Invalid deslop.toml: `max_prod_file_lines_by_lang.{lang_key}` must be at least 1."
            ));
        }
        out.insert(lang, limit);
    }
    Ok(out)
}

fn build_feature_selection(parsed: &mut RawRepoConfig) -> Result<RustFeatureSelection, String> {
    let all_features = parsed.rust_all_features;
    let no_default_features = parsed.rust_no_default_features;
    let features = std::mem::take(&mut parsed.rust_features);
    if all_features && (!features.is_empty() || no_default_features) {
        return Err(
            "Invalid deslop.toml: `rust_all_features = true` cannot be combined with `rust_features` or `rust_no_default_features = true`."
                .to_string(),
        );
    }
    if all_features {
        Ok(RustFeatureSelection::AllFeatures)
    } else if no_default_features || !features.is_empty() {
        let default_features = if no_default_features {
            DefaultFeaturesMode::DisableDefault
        } else {
            DefaultFeaturesMode::IncludeDefault
        };
        Ok(RustFeatureSelection::Selected {
            default_features,
            features,
        })
    } else {
        Ok(RustFeatureSelection::Default)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_full_deslop_toml() {
        let cfg = parse_repo_config(
            r#"
languages = ["rust", "go"]
max_prod_file_lines = 500 # keep files concise
layer_order = [
  "core",
  "pack",
  "cli",
]
ts_layer_order = ["domain", "app", "ui"]
ts_tla_specs = ["src/counter.ts"]
exclude_dirs = ["fixtures"]
disabled_rules = []
"#,
        )
        .unwrap();
        assert_eq!(cfg.languages, vec![Lang::Rust, Lang::Go]);
        assert_eq!(cfg.max_prod_file_lines, 500);
        assert_eq!(cfg.layer_order, vec!["core", "pack", "cli"]);
        assert_eq!(cfg.ts_layer_order, vec!["domain", "app", "ui"]);
        assert_eq!(cfg.ts_tla_specs, vec!["src/counter.ts"]);
        assert_eq!(cfg.exclude_dirs, vec!["fixtures"]);

        let poly = parse_repo_config(
            "max_prod_file_lines = 800\n[max_prod_file_lines_by_lang]\ngo = 450\n",
        )
        .unwrap();
        assert_eq!(poly.max_lines_for(Lang::Rust), 800);
        assert_eq!(poly.max_lines_for(Lang::Go), 450);
    }

    #[test]
    fn rejects_unknown_key_with_helpful_hint() {
        let err = parse_repo_config("bogus = 1").unwrap_err();
        assert!(err.contains("Allowed keys"), "got: {err}");
    }

    #[test]
    fn parses_rust_feature_settings_and_rejects_contradictions() {
        let ok = parse_repo_config(
            "rust_no_default_features = true\nrust_features = [\"serde\", \"tokio\"]\n",
        )
        .unwrap();
        assert_eq!(
            ok.rust_feature_selection,
            RustFeatureSelection::Selected {
                default_features: DefaultFeaturesMode::DisableDefault,
                features: vec!["serde".to_string(), "tokio".to_string()],
            }
        );

        let no_def_only = parse_repo_config("rust_no_default_features = true\n").unwrap();
        assert_eq!(
            no_def_only.rust_feature_selection,
            RustFeatureSelection::Selected {
                default_features: DefaultFeaturesMode::DisableDefault,
                features: Vec::new(),
            }
        );

        let feat_only = parse_repo_config("rust_features = [\"alloc\"]\n").unwrap();
        assert_eq!(
            feat_only.rust_feature_selection,
            RustFeatureSelection::Selected {
                default_features: DefaultFeaturesMode::IncludeDefault,
                features: vec!["alloc".to_string()],
            }
        );

        let all = parse_repo_config("rust_all_features = true\n").unwrap();
        assert_eq!(
            all.rust_feature_selection,
            RustFeatureSelection::AllFeatures
        );

        let bad = parse_repo_config("rust_all_features = true\nrust_features = [\"serde\"]\n")
            .unwrap_err();
        assert!(bad.contains("cannot be combined"), "got: {bad}");
    }

    #[test]
    fn load_repo_config_defaults_when_missing_and_reads_present_file() {
        let dir = std::env::temp_dir().join(format!("deslop-cfg-load-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let absent = load_repo_config(&dir).unwrap();
        assert_eq!(
            absent.max_prod_file_lines,
            RepoConfig::default().max_prod_file_lines
        );

        fs::write(dir.join("deslop.toml"), "max_prod_file_lines = 123\n").unwrap();
        let present = load_repo_config(&dir).unwrap();
        assert_eq!(present.max_prod_file_lines, 123);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn parses_custom_rules_and_rejects_short_copy() {
        let cfg = parse_repo_config(
            r#"
[[custom_rules]]
id = "PROJ_NO_RAW_SQL"
lang = "rust"
severity = "error"
forbid = "sql_query("
glob = "src/**"
summary = "Disallows raw dynamic SQL builders outside repository module."
why = "Raw SQL string interpolation risks injection and bypasses prepared query helpers."
fix = "Route queries through typed `db::queries::*` wrappers instead."
"#,
        )
        .unwrap();
        assert_eq!(cfg.custom_rules.len(), 1);
        assert_eq!(cfg.custom_rules[0].id, "PROJ_NO_RAW_SQL");
        assert_eq!(cfg.custom_rules[0].lang, Some(Lang::Rust));

        let bad = parse_repo_config(
            "[[custom_rules]]\nid = \"PROJ_BAD\"\nforbid = \"x\"\nsummary = \"too short\"\nwhy = \"valid technical explanation here\"\nfix = \"valid technical fix here\"\n",
        )
        .unwrap_err();
        assert!(bad.contains("summary"), "got: {bad}");

        let multi = parse_repo_config(
            r#"
[[custom_rules]]
id = "PROJ_OPEN_WORLD"
severity = "error"
forbid_any = ["\"alpha\"", "\"beta\""]
exclude_globs = ["src/seed.rs", "src/vocab/**"]
summary = "Disallows hardcoded identity literals outside seed tables."
why = "Hardcoded persona or host names break open-world extensibility."
fix = "Route behavior through capabilities or live catalog configuration."
"#,
        )
        .unwrap();
        assert_eq!(
            multi.custom_rules[0].forbid_patterns,
            vec!["\"alpha\"", "\"beta\""]
        );
        assert_eq!(
            multi.custom_rules[0].exclude_globs,
            vec!["src/seed.rs", "src/vocab/**"]
        );

        let empty_pat = parse_repo_config(
            "[[custom_rules]]\nid = \"PROJ_EMPTY\"\nforbid_any = [\"\"]\nsummary = \"valid summary text here\"\nwhy = \"valid technical explanation here\"\nfix = \"valid technical fix here\"\n",
        )
        .unwrap_err();
        assert!(empty_pat.contains("forbid_any"), "got: {empty_pat}");
    }
}
