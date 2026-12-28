//! What each language has: the files that have it, its grammar, its query, its tokens and its size limit. The rules
//! are in `docs/specs/languages.md`.

use std::{path::Path, sync::LazyLock};

use verstack_text::Snapshot;

use crate::{Language, Tokens, highlight::Rules, tokens};

pub(crate) static JSON: LazyLock<Rules> =
    LazyLock::new(|| Rules::new(Language::Json, include_str!("json.scm")));
pub(crate) static TOML: LazyLock<Rules> =
    LazyLock::new(|| Rules::new(Language::Toml, include_str!("toml.scm")));
pub(crate) static YAML: LazyLock<Rules> =
    LazyLock::new(|| Rules::new(Language::Yaml, include_str!("yaml.scm")));

/// As Finder counts it, so that a file that Finder shows as 20 MB is 20 MB for the limit too.
const MB: usize = 1_000_000;

impl Language {
    /// The language of a file by its name, its folder and, for a few names, the first character of `text` that is
    /// not whitespace. A whole name wins over an extension. `None`: Verstack does not know this language, and the
    /// file is plain text.
    pub fn of_path(path: &Path, text: &Snapshot) -> Option<Self> {
        use Language::*;
        let name = path.file_name()?.to_str()?;
        let folder = path.parent().and_then(Path::file_name);
        let config = |stem| {
            name.strip_prefix(stem).is_some_and(|rest| {
                rest.ends_with(".json") && (rest.starts_with('.') || rest.starts_with('-'))
            })
        };
        let by_name = match name {
            "Cargo.lock" | "uv.lock" | "poetry.lock" | "rust-toolchain" => Some(Toml),
            "config" if folder.is_some_and(|folder| folder == ".cargo") => Some(Toml),
            "flake.lock" | "deno.lock" | "composer.lock" => Some(Json),
            ".babelrc" | ".babelrc.json" | "babel.config.json" | ".eslintrc.json" | ".swcrc"
            | "bun.lock" | "devcontainer.json" | ".devcontainer.json" => Some(JsonWithComments),
            _ if config("tsconfig") || config("jsconfig") => Some(JsonWithComments),
            _ if name.ends_with(".json") && folder.is_some_and(|folder| folder == ".vscode") => {
                Some(JsonWithComments)
            }
            _ if name.ends_with(".js.map") || name.ends_with(".css.map") => Some(Json),
            // A config of JavaScript tools in JSON with Comments or in YAML.
            ".prettierrc" | ".eslintrc" | ".stylelintrc" => {
                let first = (text.chunks(0..text.len()))
                    .flat_map(str::chars)
                    .find(|c| !c.is_whitespace());
                Some(match first {
                    Some('{' | '[') => JsonWithComments,
                    _ => Yaml,
                })
            }
            _ => None,
        };
        by_name.or_else(|| match path.extension()?.to_str()? {
            "rs" => Some(Rust),
            "toml" => Some(Toml),
            "json" | "jsonl" | "ndjson" | "webmanifest" | "har" | "geojson" => Some(Json),
            "jsonc" => Some(JsonWithComments),
            "yaml" | "yml" => Some(Yaml),
            _ => None,
        })
    }

    /// `None`: the editor uses the rules of a file without a language. Only Rust has its own rules yet.
    pub fn tokens(self) -> Option<&'static Tokens> {
        match self {
            Language::Rust => Some(&tokens::RUST),
            Language::Json | Language::JsonWithComments | Language::Toml | Language::Yaml => None,
        }
    }

    /// The largest text, in bytes, that gets a tree. A larger one takes too much memory or parses too slowly after
    /// each key.
    pub fn limit(self) -> usize {
        match self {
            Language::Rust => 7 * MB,
            Language::Json | Language::JsonWithComments => 20 * MB,
            Language::Toml => 10 * MB,
            Language::Yaml => 3 * MB / 2,
        }
    }

    pub(crate) fn grammar(self) -> tree_sitter::Language {
        match self {
            Language::Rust => tree_sitter_rust::LANGUAGE.into(),
            // Its grammar accepts comments in each file.
            Language::Json | Language::JsonWithComments => tree_sitter_json::LANGUAGE.into(),
            Language::Toml => tree_sitter_toml_ng::LANGUAGE.into(),
            Language::Yaml => tree_sitter_yaml::LANGUAGE.into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use verstack_text::Document;

    use crate::{Language, Parser, highlight};

    /// A node that a new version of a grammar renames, or a capture without a kind, stops the parse of each file of
    /// the language.
    #[test]
    fn each_query_fits_its_grammar() {
        for language in [
            Language::Rust,
            Language::Json,
            Language::JsonWithComments,
            Language::Toml,
            Language::Yaml,
        ] {
            Parser::new(language);
            highlight::rules(language);
        }
    }

    #[test]
    fn a_whole_name_wins_over_the_extension() {
        use Language::*;
        let cases = [
            ("Cargo.lock", "", Some(Toml)),
            ("project/.cargo/config", "", Some(Toml)),
            ("project/config", "", None),
            ("tsconfig.json", "", Some(JsonWithComments)),
            ("tsconfig.base.json", "", Some(JsonWithComments)),
            ("tsconfig-app.json", "", Some(JsonWithComments)),
            (".vscode/settings.json", "", Some(JsonWithComments)),
            ("package.json", "", Some(Json)),
            ("app.js.map", "", Some(Json)),
            ("app.map", "", None),
            (".prettierrc", "\n  {", Some(JsonWithComments)),
            (".prettierrc", "semi: false", Some(Yaml)),
        ];
        for (path, text, language) in cases {
            let snapshot = Document::new(text).snapshot();
            assert_eq!(
                Language::of_path(Path::new(path), &snapshot),
                language,
                "{path}"
            );
        }
    }
}
