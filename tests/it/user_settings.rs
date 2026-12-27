//! What a project's `satex.yaml`, maybe someone else's, may set: no program, output file, cache folder, address or port.

use satex::project::config::{Config, Profile, bounds, keys, schema, user_key, user_keys, warned};
use std::path::Path;

/// Settings a project may set although their value is free text, a path or a list. None names a
/// program, an output file, a cache folder, an address or a port. An entry is a whole setting (a map
/// counts with its keys), never a section. A new setting is added here, or marked `user_only` at its definition.
/// Two lists with built-in entries are words no run can tell: `lints.abbreviation-space.languages` (typography
/// norms; TeX knows nothing of the space in `z. B.`) and `lints.ignored-request.messages` (which English wording
/// of a raised warning says that a request had no effect). Both are matched against text only.
const FREE: &str = "
    analysis.join_paths_at answer bib.corporate bib.style cache.index.class cache.index.common cache.index.engines
    cache.index.packages clock package_clones.definers package_clones.files package_clones.folders package_clones.ignore compile.clock compile.snapshots
    depp.renames depp.rules docs.comment_markers docs.declaration_commands docs.declaration_environments
    docs.declare_environments docs.describe docs.doc_root docs.option_declarers docs.option_tables
    docs.engine_manuals docs.extensions docs.l3doc_environments docs.labels
    docs.ltxdoc_environments docs.named_environments docs.reads docs.source_root
    docs.usage_blocks docs.usage_environments expand_in_reports l3build.config l3build.engines
    l3build.files l3build.module l3build.tests latex_alternatives lint_off lints.clones.ignore
    lints.abbreviation-space.languages lints.count-mismatch.loose lints.count-mismatch.numbers
    lints.footnote-before-punctuation.languages lints.hand-set-ordinal.languages lints.clones.scope lints.comment-marker.markers lints.early.bibliographies
    lints.early.citations lints.early.graphic_extensions lints.early.graphics
    lints.early.inline_verbatim lints.early.inputs lints.early.labels lints.early.packages
    lints.early.references lints.early.verbatim lints.ellipsis-dots.center lints.ignored-request.messages lints.links.commands
    lints.links.doi_commands lints.package-successor.successors lints.quiet-arguments.commands
    lints.sentence-capital.exceptions lints.sentence-capital.languages
    lints.spelled-out-macro.equivalence lints.style-prompt.categories lints.style-prompt.keep
    lints.unused-definition.ignore lints.unused-definition.private lints.user-pattern.patterns
    lints.user-pattern.regexes lints.wrong-dash.except load.alone load.build_extensions load.product
    load.expect load.skip load.tex_extensions load.tools load.unpack magic.prefixes opaque_conditionals paths.bibinputs paths.bstinputs
    paths.encfonts paths.output_directory paths.texinputs paths.tfmfonts playground.font
    playground.math_inline playground.pdf_zoom playground.shortcuts playground.theme
    playground.tint_argument playground.tint_macro playground.tint_moved playground.typeset_layers
    plugins.augment preload pretex project.frozen project.root search_paths stubs
    texlive.max texlive.min texlive.year texlive.years trace_file trace_lines trace_steps trace_stop
    type_plugins.color.name type_plugins.font.fonts type_plugins.font.sizes
    type_plugins.units.units
";

/// Bug: `type_plugins.language.pygmentize`, `gaps.file` and `lsp.port` were added without a thought for whose
/// `satex.yaml` sets them.
#[test]
fn each_setting_of_free_text_is_the_users_own_or_listed() {
    let schema = schema("");
    let is_enum = |key: &str| {
        let at = key.split('.').try_fold(&schema, |s, k| s["properties"].get(k));
        at.is_some_and(|s| s.get("enum").is_some())
    };
    let free = |key: &str, value: &serde_json::Value| match value {
        serde_json::Value::String(s) => s.parse::<bytesize::ByteSize>().is_err() && !is_enum(key),
        serde_json::Value::Array(items) => !items.iter().any(|i| i.is_number()),
        serde_json::Value::Null | serde_json::Value::Object(_) => !is_enum(key),
        serde_json::Value::Number(_) => key.ends_with("port"),
        serde_json::Value::Bool(_) => false,
    };
    let listed: Vec<&str> = FREE.split_whitespace().collect();
    let allowed = |key: &str| {
        let of_map = |l: &&str| key.strip_prefix(*l).is_some_and(|rest| rest.is_empty() || rest.starts_with('.'));
        listed.iter().any(of_map) || key.starts_with("conventions.") || key.starts_with("profiles.")
    };
    let open: Vec<String> =
        keys().into_iter().filter(|(k, v)| free(k, v) && !user_key(k) && !allowed(k)).map(|(k, _)| k).collect();
    assert!(open.is_empty(), "mark `user_only` or list as harmless: {open:?}");
    let both: Vec<&&str> = listed.iter().filter(|l| user_key(l)).collect();
    assert!(both.is_empty(), "listed and the user's own: {both:?}");
}

/// The settings that only the user sets say so where they are documented.
#[test]
fn a_user_setting_is_documented_as_one() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let schema = schema(&std::fs::read_to_string(root.join("satex.yaml")).unwrap());
    for key in user_keys() {
        let at = key.split('.').fold(&schema, |s, k| &s["properties"][k]);
        let said = at["description"].as_str().unwrap_or_default();
        assert!(said.to_lowercase().contains("only your own config"), "{key}: {said}");
    }
}

/// Bug: it said `playground.compile_after: 0` ("builds only on request") while the playground built a second after the
/// edits rest. `profiles` holds what each kind of input changes, no defaults.
#[test]
fn the_reference_file_states_the_defaults() {
    let mut said = Config::default();
    said.merge(&Path::new(env!("CARGO_MANIFEST_DIR")).join("satex.yaml")).unwrap();
    let (said, real) = (serde_json::to_value(&said).unwrap(), serde_json::to_value(Config::default()).unwrap());
    let at = |tree: &serde_json::Value, key: &str| key.split('.').fold(tree.clone(), |t, k| t[k].clone());
    let differ: Vec<String> = (keys().keys())
        .filter(|key| !key.starts_with("profiles.") && at(&said, key) != at(&real, key))
        .map(|key| format!("{key}: {} in satex.yaml, {} built in", at(&said, key), at(&real, key)))
        .collect();
    assert!(differ.is_empty(), "{differ:#?}");
}

/// What `yaml` as a project's `satex.yaml` makes of the settings, `profile` applied.
fn project(name: &str, yaml: &str, profile: Profile) -> Config {
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join(format!("satex-user-settings-{name}")));
    std::fs::write(dir.join("satex.yaml"), format!("project: {{ignore_other_configs: true}}\n{yaml}")).unwrap();
    let mut cfg = crate::support::settings(&dir);
    cfg.apply_profile(profile).unwrap_or_default();
    cfg
}

/// Every user setting of `cfg`.
fn own(cfg: &Config) -> Vec<(String, serde_json::Value)> {
    let tree = serde_json::to_value(cfg).unwrap();
    user_keys().iter().map(|key| (key.clone(), key.split('.').fold(&tree, |t, k| &t[k]).clone())).collect()
}

/// How a key is written.
type Spelling<'a> = &'a dyn Fn(&str) -> String;

/// `key` set to `value`, each part of the path written by `part`.
fn nested(key: &str, value: &str, part: Spelling) -> String {
    key.rsplit('.').fold(value.to_string(), |inner, k| format!("{{{}: {inner}}}", part(k)))
}

/// Bug: `cache+: {dir: ...}` and `profiles.document.cache.dir` moved the cache folder past the check for `cache.dir`.
#[test]
fn no_spelling_lets_a_project_set_a_user_setting() {
    let (default, schema) = (own(&Config::default()), schema(""));
    let spellings: [(&str, Spelling); 6] = [
        ("plain", &|k| k.to_string()),
        // the `-` a rule's option may still be written with
        ("dash", &|k| k.replace('_', "-")),
        ("plus", &|k| format!("{k}+")),
        ("plus2", &|k| format!("{k}++")),
        ("tag", &|k| format!("!t {k}")),
        ("quoted", &|k| format!("\"{k}\"")),
    ];
    for (key, was) in &default {
        let value = match was {
            serde_json::Value::Bool(b) => (!b).to_string(),
            serde_json::Value::Number(_) => "4711".into(),
            serde_json::Value::Array(_) => "[evil]".into(),
            serde_json::Value::Object(_) => "{evil: evil}".into(),
            serde_json::Value::String(s) if s.parse::<bytesize::ByteSize>().is_ok() => "4711".into(),
            _ if key == "lsp.port" => "4711".into(),
            // one of the values it takes, else free text
            _ => {
                let setting = key.split('.').fold(&schema, |node, part| &node["properties"][part]);
                let values = setting["enum"].as_array().into_iter().flatten();
                values.rev().find(|value| *value != was).and_then(|value| value.as_str()).unwrap_or("evil").into()
            }
        };
        // the value is one the setting takes: the user's own way in sets it
        let mut cfg = Config::default();
        cfg.set(key, &value).unwrap();
        assert_ne!(own(&cfg), default, "{key}={value} changes nothing: the test proves nothing");
        for (name, part) in &spellings {
            let tree = nested(key, &value, part);
            for tree in [tree.clone(), format!("{{<<: {tree}}}"), format!("{{<<: [{tree}]}}")] {
                let body = |text: &str| text[1..text.len() - 1].to_string();
                for yaml in [
                    body(&tree),
                    format!("profiles: {{document: {tree}}}"),
                    format!("profiles+: {{document+: {tree}, package+: {tree}}}"),
                    format!("!t profiles: !t {{document: !t {tree}}}"),
                    format!("profiles: {{document: {{profiles: {{document: {tree}}}}}}}"),
                ] {
                    for profile in [Profile::Document, Profile::Package] {
                        assert_eq!(own(&project("spelling", &yaml, profile)), default, "{name}: {yaml}");
                    }
                }
            }
        }
    }
}

/// Pins two conventions inside `lints` (`min_tokens` beside `min-length`), where the wrong guess was an unknown key
/// that left the whole file out.
#[test]
fn a_rules_option_reads_in_its_old_spelling() {
    let yaml = "lints: {spelled-out-macro: {min-length: 7}, early: {inline-verbatim+: [code]}}\n\
                profiles: {package: {lints: {links: {doi-commands: [mydoi]}}}}";
    let old = project("dash", yaml, Profile::Package);
    assert_eq!(old.lints.spelled_out_macro.min_length, 7);
    assert_eq!(old.lints.links.doi_commands, ["mydoi"]);
    assert_eq!(old.lints.early.inline_verbatim, ["verb", "lstinline", "mintinline", "code"]);
    let mut set = Config::default();
    set.set("lints.low-contrast-color.large-ratio", "2").unwrap();
    set.set("lints.links", "{host-interval-ms: 9, cache-days: 2}").unwrap();
    assert_eq!((set.lints.links.host_interval_ms, set.lints.links.cache_days), (9, 2));
    assert_eq!(set.lints.low_contrast_color.large_ratio, 2.0);
    // the copies packages share had the rule's name: `clones` at the top is now `package_clones`
    set.set("clones.min_tokens", "5").unwrap();
    assert_eq!((set.package_clones.min_tokens, set.lints.clones.min_tokens), (5, 40));
    assert!(user_key("lints.links.doi-resolver"), "the old spelling of a user setting is the user's too");
    let option =
        |key: &str| key.strip_prefix("lints.").and_then(|k| k.split('.').nth(1)).is_some_and(|o| o.contains('-'));
    let dashed: Vec<String> = keys().into_iter().map(|(k, _)| k).filter(|k| option(k)).collect();
    assert!(dashed.is_empty(), "options written with `-`: {dashed:?}");
}

/// Pins two ways round the name check: a list (serde reads it by position) and an old flat name.
#[test]
fn no_shape_of_a_section_lets_a_project_set_a_user_setting() {
    let default = own(&Config::default());
    for yaml in [
        "cache: [true, /evil]",
        "cache+: [true, /evil]",
        "cache: !t [true, /evil]",
        "gaps: [true, true, /evil]",
        "lsp: [4711, 0.0.0.0]",
        "cache_dir: /evil",
        "gaps_log: /evil",
        "profiles: {document: {cache_dir: /evil, gaps_log: /evil}}",
        "profiles: {document: {cache: [true, /evil]}}",
        "profiles: {package: {cache_dir++: /evil}}",
        "profiles: [{cache: {dir: /evil}}]",
    ] {
        for profile in [Profile::Document, Profile::Package] {
            assert_eq!(own(&project("shape", yaml, profile)), default, "{yaml}");
        }
    }
    for key in
        ["cache.dir", "cache.dir+", "cache_dir", "gaps_log", "lints", "lints.links", "lsp", "lints.links.eprint.x"]
    {
        assert!(user_key(key), "%\\satex@configure may set {key}");
    }
    assert!(!user_key("limits.steps") && !user_key("compile.passes"));
}

/// A folder outside the tests' own, where `ignore_other_configs` leaves the user's config out.
fn outside(name: &str) -> satex::util::TestDir {
    satex::util::TestDir::new(&format!("user-settings-{name}"))
}

/// Runs `satex` in `dir` on a small document cut after two steps (a logged gap), with `own` as the user's config. Returns its stderr.
fn warnings(dir: &Path, own: &str, project: &str) -> String {
    std::fs::create_dir_all(dir.join("config/satex")).unwrap();
    std::fs::write(dir.join("config/satex/satex.yaml"), own).unwrap();
    std::fs::write(dir.join("satex.yaml"), project).unwrap();
    std::fs::write(dir.join("main.tex"), "\\relax\\relax\\relax\\relax\n").unwrap();
    let out = crate::support::satex()
        .args(["lint", "-f", "main.tex", "--set", "kernel=plain", "--set", "limits.steps=2"])
        .envs([("XDG_CONFIG_HOME", dir.join("config")), ("HOME", dir.to_path_buf()), ("APPDATA", dir.join("config"))])
        .current_dir(dir)
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stderr).into_owned()
}

/// Bug: a project's `gaps.file` made satex append to any file of the user's.
#[test]
fn a_projects_log_file_is_refused_and_the_users_own_is_written() {
    let dir = outside("log");
    let (mine, theirs) = (dir.join("mine.ndjson"), dir.join("theirs.ndjson"));
    let file = |path: &Path| format!("gaps: {{file: '{}'}}\n", crate::support::tex_path(path));
    let said = warnings(&dir, &file(&mine), &file(&theirs));
    assert!(said.contains("gaps.file ignored: only the user's own config"), "{said}");
    assert!(said.contains("--set") && said.contains("config"), "{said}");
    assert!(!theirs.exists() && mine.exists(), "the user's own log is written, the project's is not");
    // `section+: {}` replaced the whole section, and an empty file or a list dropped all settings, with what the user set.
    for project in ["gaps+: {}\n", "", "# nothing\n", "[]\n"] {
        std::fs::remove_file(&mine).unwrap();
        warnings(&dir, &file(&mine), project);
        assert!(mine.exists(), "`{project}` dropped the user's log file");
    }
    let said = warnings(&dir, "", &format!("profiles: {{document: {{{}}}}}\n", file(&theirs).trim()));
    assert!(said.contains("profiles.document.gaps.file ignored"), "{said}");
    assert!(!theirs.exists());
    let cfg = {
        let mut cfg = Config::default();
        cfg.merge(&dir.join("satex.yaml")).unwrap();
        cfg.apply_profile(Profile::Document).unwrap();
        cfg
    };
    assert_eq!(cfg.gaps.file.as_deref(), Some(theirs.as_path()), "`--config` sets it, also in a profile");
}

/// SaTeX's own `satex.yaml` writes out every default: as a project's file it warns of nothing.
#[test]
fn the_repository_settings_load_without_a_refusal() {
    let dir = outside("repo");
    let repo = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("satex.yaml")).unwrap();
    let said = warnings(&dir, "", &repo);
    assert!(!said.contains("ignored"), "{said}");
}

/// Bug: the switch dropped all of the user's config.
#[test]
fn a_project_that_ignores_other_configs_keeps_what_only_the_user_sets() {
    let dir = outside("ignore");
    let mine = dir.join("mine.ndjson");
    let path = crate::support::tex_path(&mine);
    for own in [
        format!("gaps: {{log: false, file: '{path}'}}\n"),
        format!("gaps: {{log: false}}\nprofiles: {{plain: {{gaps: {{log: false, file: '{path}'}}}}}}\n"),
    ] {
        warnings(&dir, &own, "project: {ignore_other_configs: false}\n");
        assert!(!mine.exists(), "the user switched the log off: {own}");
        let said = warnings(&dir, &own, "project: {ignore_other_configs: true}\n");
        assert!(!said.contains("ignored"), "{said}");
        assert!(mine.exists(), "the project dropped the user's log file: {own}");
        std::fs::remove_file(&mine).unwrap();
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// The settings by which one project could delete caches of the others are the user's own.
#[test]
fn the_bounds_of_shared_caches_are_the_users_own() {
    for key in ["limits.cache_size", "limits.checkpoint_disk", "compile.formats", "cache.dir"] {
        assert!(user_keys().iter().any(|k| k == key), "{key}");
    }
}

/// No test reads the developer's own config: each goes through the test support, which names an
/// empty one. Pins: tests relied on `ignore_other_configs` for that, and those without it did not.
#[test]
fn tests_read_settings_through_the_support_alone() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/it");
    let (read, run) = (concat!("Config::", "discover"), concat!("CARGO_BIN_EXE_", "satex\""));
    for file in std::fs::read_dir(dir).unwrap().flatten().map(|e| e.path()) {
        let Ok(text) = std::fs::read_to_string(&file) else { continue };
        if file.ends_with("support.rs") {
            continue;
        }
        assert!(!text.contains(read), "{}: use support::settings", file.display());
        assert!(
            !text.contains(run) || text.contains("support::user_config()"),
            "{}: use support::satex",
            file.display()
        );
    }
    assert_eq!(own(&crate::support::settings(&crate::support::tmp_root())), own(&Config::default()));
}

/// A project's file lowers what a run may take and never raises it, also where 0 lifts a limit, in every section, as
/// `limits+` and in a profile. The user's own word raises it.
#[test]
fn a_project_only_lowers_a_bound() {
    let number = |v: &serde_json::Value| {
        v.as_u64().or_else(|| Some(v.as_str()?.parse::<bytesize::ByteSize>().ok()?.as_u64())).unwrap()
    };
    let defaults = serde_json::to_value(Config::default()).unwrap();
    let at = |tree: &serde_json::Value, key: &str| number(key.split('.').fold(tree, |t, k| &t[k]));
    let tree = |value: &dyn Fn(&str, u64, bool) -> u64, plus: &str| {
        let mut out = serde_json::json!({});
        for (key, or_none) in bounds() {
            let (section, name) = key.rsplit_once('.').unwrap();
            out[format!("{section}{plus}")][name] = value(key, at(&defaults, key), *or_none).into();
        }
        out.to_string()
    };
    assert!(bounds().iter().any(|(key, none)| key == "limits.seconds" && *none));
    for key in ["limits.steps", "archive.max_files", "lua.memory", "updates.max_bytes"] {
        assert!(bounds().iter().any(|(k, _)| k == key), "{key}");
    }
    let load = |yaml: String| {
        let dir = crate::support::scratch_dir(crate::support::tmp_root().join("satex-user-settings-bounds"));
        std::fs::write(dir.join("satex.yaml"), yaml).unwrap();
        let mut cfg = crate::support::settings(&dir);
        cfg.apply_profile(Profile::Document).unwrap();
        cfg
    };
    // a file with a value past its setting's own limit is refused as a whole, and shows nothing here
    let schema = schema(include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/satex.yaml")));
    let most =
        |key: &str| key.split('.').fold(&schema, |s, k| &s["properties"][k])["maximum"].as_u64().unwrap_or(u64::MAX);
    let raise = |key: &str, was: u64, or_none| if or_none { 0 } else { most(key).min(was + 1) };
    // each bound by the rule itself, also one whose default is the most it takes
    for (key, or_none) in bounds() {
        let was = at(&defaults, key);
        let low = if *or_none { was.max(1) } else { was.min(most(key) - 1) };
        let with = |value: u64| {
            let mut cfg = Config::default();
            cfg.set(key, &value.to_string()).unwrap();
            cfg
        };
        let (low, high) = (with(low), with(raise(key, low, *or_none)));
        assert_eq!(high.raised(&low), [key.as_str()]);
        assert!(low.raised(&high).is_empty(), "{key}: lowering it is no raise");
    }
    for raised in [tree(&raise, ""), tree(&raise, "+")] {
        for yaml in [raised.clone(), format!("{{profiles: {{document: {raised}}}}}")] {
            let (mut cfg, said) = warned(|| load(yaml.clone()));
            assert!(said.iter().any(|s| s.contains("limits.steps ignored")), "{yaml} is not read: {said:?}");
            let now = serde_json::to_value(&cfg).unwrap();
            let past: Vec<&str> =
                bounds().iter().map(|(key, _)| key.as_str()).filter(|k| at(&now, k) != at(&defaults, k)).collect();
            assert!(past.is_empty(), "a project raised {past:?}");
            cfg.set("limits.seconds", "0").unwrap();
            assert_eq!(cfg.limits.seconds, 0, "the user's own word");
        }
    }
    let now = serde_json::to_value(load(tree(&|_, was, _| was.saturating_sub(1), ""))).unwrap();
    for (key, _) in bounds() {
        assert_eq!(at(&now, key), at(&defaults, key).saturating_sub(1), "{key}");
    }
}
