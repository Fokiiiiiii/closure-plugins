//! Every plugin speaks each of its languages fully, and every message key its code names is in its catalog.
//! A key missing from the catalog shows up in Discord or on the dashboard as the raw key.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

/// Literals that look like a plugin's message keys but name something else.
const NOT_KEYS: &[&str] = &[];

fn crates_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_default()
}

/// Message ids (`id`) and attribute ids (`id.attribute`) of a Fluent catalog.
fn catalog_keys(source: &str) -> BTreeSet<String> {
    let mut keys = BTreeSet::new();
    let mut current: Option<String> = None;
    for line in source.lines() {
        let Some((head, _)) = line.split_once('=') else {
            continue;
        };
        let name = head.trim();
        if line.starts_with(|c: char| c.is_ascii_alphabetic() || c == '-') && is_identifier(name) {
            keys.insert(name.to_owned());
            current = Some(name.to_owned());
        } else if line.starts_with(char::is_whitespace)
            && let Some(attribute) = name.strip_prefix('.')
            && is_identifier(attribute)
            && let Some(message) = &current
        {
            keys.insert(format!("{message}.{attribute}"));
        }
    }
    keys
}

fn is_identifier(text: &str) -> bool {
    let text = text.strip_prefix('-').unwrap_or(text);
    text.starts_with(|c: char| c.is_ascii_alphabetic())
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            out.push(path);
        }
    }
}

/// String literals shaped like a message key: lowercase words joined by `-`, maybe with `.attribute`.
fn key_literals(source: &str) -> Vec<&str> {
    let mut found = Vec::new();
    for (index, piece) in source.split('"').enumerate() {
        // Odd pieces are inside quotes; escapes and raw strings only cause misses, never false keys.
        if index % 2 == 1
            && piece.contains('-')
            && !piece.ends_with(['-', '.'])
            && piece.starts_with(|c: char| c.is_ascii_lowercase())
            && piece.chars().all(|c| {
                c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '_' | '.')
            })
        {
            found.push(piece);
        }
    }
    found
}

struct Plugin {
    name: String,
    dir: PathBuf,
    en: String,
    /// Every other language's catalog, by its tag (`ja`, `es`, ...).
    others: Vec<(String, String)>,
}

fn plugins() -> Vec<Plugin> {
    let mut plugins = Vec::new();
    let Ok(entries) = fs::read_dir(crates_dir()) else {
        return plugins;
    };
    for entry in entries.flatten() {
        let dir = entry.path();
        let Ok(en) = fs::read_to_string(dir.join("locales/en.ftl")) else {
            continue;
        };
        let mut others = Vec::new();
        if let Ok(files) = fs::read_dir(dir.join("locales")) {
            for file in files.flatten() {
                let path = file.path();
                let Some(tag) = path
                    .file_stem()
                    .filter(|_| path.extension().is_some_and(|ext| ext == "ftl"))
                    .map(|stem| stem.to_string_lossy().into_owned())
                else {
                    continue;
                };
                if tag != "en"
                    && let Ok(source) = fs::read_to_string(&path)
                {
                    others.push((tag, source));
                }
            }
        }
        others.sort();
        plugins.push(Plugin {
            name: entry.file_name().to_string_lossy().into_owned(),
            dir,
            en,
            others,
        });
    }
    plugins.sort_by(|a, b| a.name.cmp(&b.name));
    plugins
}

#[test]
fn the_plugins_with_catalogs_are_found() {
    let names: Vec<String> = plugins().into_iter().map(|plugin| plugin.name).collect();
    assert!(
        names.iter().any(|name| name == "plugin-tickets"),
        "{names:?}"
    );
}

#[test]
fn every_catalog_has_the_same_messages_in_every_language() {
    for plugin in plugins() {
        let en = catalog_keys(&plugin.en);
        assert!(
            plugin.others.iter().any(|(tag, _)| tag == "ja"),
            "{}: no Japanese catalog",
            plugin.name
        );
        for (tag, source) in &plugin.others {
            let other = catalog_keys(source);
            let only_en: Vec<_> = en.difference(&other).collect();
            let only_other: Vec<_> = other.difference(&en).collect();
            assert!(
                only_en.is_empty() && only_other.is_empty(),
                "{}: missing in {tag} {only_en:?}, missing in en {only_other:?}",
                plugin.name
            );
        }
    }
}

#[test]
fn every_message_key_named_in_code_is_in_the_catalog() {
    let mut missing = Vec::new();
    for plugin in plugins() {
        let keys = catalog_keys(&plugin.en);
        // The first word of the plugin's keys (`tickets`, `config`, ...) tells its keys from other literals.
        let prefixes: BTreeSet<&str> = keys
            .iter()
            .filter_map(|key| key.split_once('-').map(|(prefix, _)| prefix))
            .filter(|prefix| !prefix.is_empty())
            .collect();
        let mut files = Vec::new();
        rust_files(&plugin.dir.join("src"), &mut files);
        for file in files {
            let Ok(source) = fs::read_to_string(&file) else {
                continue;
            };
            for literal in key_literals(&source) {
                let message = literal.split('.').next().unwrap_or(literal);
                let prefix = literal.split('-').next().unwrap_or_default();
                if prefixes.contains(prefix)
                    && !keys.contains(literal)
                    && !keys.contains(message)
                    && !NOT_KEYS.contains(&literal)
                {
                    missing.push(format!(
                        "{}: `{literal}` ({})",
                        plugin.name,
                        file.strip_prefix(&plugin.dir).unwrap_or(&file).display()
                    ));
                }
            }
        }
    }
    missing.sort();
    missing.dedup();
    assert!(
        missing.is_empty(),
        "keys missing from en.ftl:\n{}",
        missing.join("\n")
    );
}
