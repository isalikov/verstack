//! What each language has: the files that have it, its grammar, its query, its tokens and its size limit. The rules
//! are in `docs/specs/languages.md`, for JavaScript, TypeScript, CSS, SCSS, Go and protobuf in
//! `docs/specs/languages-2.md`, and for HTML and XML in `docs/specs/languages-3.md`.

use std::{path::Path, sync::LazyLock};

use verstack_text::Snapshot;

use crate::{Language, Tokens, highlight::Rules, tokens};

pub(crate) static JSON: LazyLock<Rules> =
    LazyLock::new(|| Rules::new(&Language::Json.grammar(), include_str!("json.scm")));
pub(crate) static TOML: LazyLock<Rules> =
    LazyLock::new(|| Rules::new(&Language::Toml.grammar(), include_str!("toml.scm")));
pub(crate) static YAML: LazyLock<Rules> =
    LazyLock::new(|| Rules::new(&Language::Yaml.grammar(), include_str!("yaml.scm")));
pub(crate) static MARKDOWN: LazyLock<Rules> =
    LazyLock::new(|| Rules::new(&Language::Markdown.grammar(), include_str!("markdown.scm")));
static MARKDOWN_INLINE: LazyLock<Rules> =
    LazyLock::new(|| Rules::new(&markdown_inline(), include_str!("markdown_inline.scm")));
// The query of each grammar is its own part, then the part that the grammars share. Of two patterns that capture the
// same node the earlier one wins, so the general patterns come last.
pub(crate) static JAVASCRIPT: LazyLock<Rules> = LazyLock::new(|| {
    let parts = [JSX_QUERY, include_str!("javascript.scm"), ECMA_QUERY];
    Rules::new(&Language::JavaScript.grammar(), &parts.concat())
});
pub(crate) static TYPESCRIPT: LazyLock<Rules> = LazyLock::new(|| {
    Rules::new(
        &Language::TypeScript.grammar(),
        &[TYPESCRIPT_QUERY, ECMA_QUERY].concat(),
    )
});
pub(crate) static TSX: LazyLock<Rules> = LazyLock::new(|| {
    let parts = [JSX_QUERY, TYPESCRIPT_QUERY, ECMA_QUERY];
    Rules::new(&Language::Tsx.grammar(), &parts.concat())
});
pub(crate) static CSS: LazyLock<Rules> =
    LazyLock::new(|| Rules::new(&Language::Css.grammar(), CSS_QUERY));
pub(crate) static SCSS: LazyLock<Rules> = LazyLock::new(|| {
    Rules::new(
        &Language::Scss.grammar(),
        &[include_str!("scss.scm"), CSS_QUERY].concat(),
    )
});
pub(crate) static GO: LazyLock<Rules> =
    LazyLock::new(|| Rules::new(&Language::Go.grammar(), include_str!("go.scm")));
pub(crate) static PROTOBUF: LazyLock<Rules> =
    LazyLock::new(|| Rules::new(&Language::Protobuf.grammar(), include_str!("protobuf.scm")));
pub(crate) static HTML: LazyLock<Rules> = LazyLock::new(|| {
    let mut rules = Rules::new(&Language::Html.grammar(), include_str!("html.scm"));
    // `<!DOCTYPE html>` is an attribute with a name and brackets of their own.
    rules.attribute_parts = true;
    rules
});
pub(crate) static XML: LazyLock<Rules> =
    LazyLock::new(|| Rules::new(&Language::Xml.grammar(), include_str!("xml.scm")));

const ECMA_QUERY: &str = include_str!("ecma.scm");
const JSX_QUERY: &str = include_str!("jsx.scm");
const TYPESCRIPT_QUERY: &str = include_str!("typescript.scm");
const CSS_QUERY: &str = include_str!("css.scm");

/// As Finder counts it, so that a file that Finder shows as 20 MB is 20 MB for the limit too.
const MB: usize = 1_000_000;

impl Language {
    /// The language of a file by its name, its folder and, for a few names, the first character of `text` that is
    /// not whitespace. A whole name wins over an extension. A file without an extension can have the program of a
    /// script on its first line, after `#!`, or start with `<?xml`. `None`: Verstack does not know this language, and
    /// the file is plain text.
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
        let Some(extension) = path.extension() else {
            return by_name.or_else(|| script(text)).or_else(|| {
                (text.text(0..text.clip(5.min(text.len()))) == "<?xml").then_some(Xml)
            });
        };
        by_name.or_else(|| match extension.to_str()? {
            "rs" => Some(Rust),
            "toml" => Some(Toml),
            "json" | "jsonl" | "ndjson" | "webmanifest" | "har" | "geojson" => Some(Json),
            "jsonc" => Some(JsonWithComments),
            "yaml" | "yml" => Some(Yaml),
            "md" | "markdown" | "mdown" | "mkd" => Some(Markdown),
            "js" | "mjs" | "cjs" | "jsx" => Some(JavaScript),
            "ts" | "mts" | "cts" => Some(TypeScript),
            "tsx" => Some(Tsx),
            "css" => Some(Css),
            "scss" => Some(Scss),
            "go" => Some(Go),
            "proto" => Some(Protobuf),
            "html" | "htm" | "xhtml" => Some(Html),
            "svg" | "xml" | "xsd" | "xsl" | "xslt" | "plist" | "rss" | "atom" | "csproj"
            | "props" | "targets" | "xaml" | "storyboard" | "xib" | "iml" | "wsdl" | "kml"
            | "gpx" | "xlf" | "xliff" => Some(Xml),
            _ => None,
        })
    }

    pub fn tokens(self) -> &'static Tokens {
        match self {
            Language::Rust => &tokens::RUST,
            Language::Json => &tokens::JSON,
            Language::JsonWithComments => &tokens::JSON_WITH_COMMENTS,
            Language::Toml | Language::Yaml => &tokens::TOML_AND_YAML,
            Language::Markdown => &tokens::MARKDOWN,
            Language::JavaScript | Language::Tsx => &tokens::JSX,
            Language::TypeScript | Language::Go => &tokens::JAVASCRIPT_AND_GO,
            Language::Css => &tokens::CSS,
            Language::Scss | Language::Protobuf => &tokens::SCSS_AND_PROTOBUF,
            Language::Html | Language::Xml => &tokens::MARKUP,
        }
    }

    /// One unit of indent. Rust has 4 spaces, and Go a tab, as gofmt does. Another language takes the unit of the
    /// file, else 2 spaces, and 4 in TOML. In JavaScript, TypeScript, CSS, SCSS, protobuf, HTML and XML the unit of
    /// the file can be a tab. The rules are in section 5 of `docs/specs/languages.md` and `docs/specs/languages-2.md`.
    pub fn indent_unit(self, text: &Snapshot) -> &'static str {
        match self {
            Language::Rust => "    ",
            Language::Go => "\t",
            Language::Toml => tokens::unit_of(text, false).unwrap_or("    "),
            Language::Json | Language::JsonWithComments | Language::Yaml | Language::Markdown => {
                tokens::unit_of(text, false).unwrap_or("  ")
            }
            _ => tokens::unit_of(text, true).unwrap_or("  "),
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
            Language::Markdown => MB,
            // Minified code has three times more nodes per byte.
            Language::JavaScript => 7 * MB / 2,
            Language::TypeScript | Language::Tsx | Language::Css | Language::Scss => 12 * MB,
            Language::Go => 7 * MB,
            Language::Protobuf => 20 * MB,
            Language::Html => 15 * MB,
            // The XML grammar keeps each character of an attribute value as a node.
            Language::Xml => 5 * MB / 2,
        }
    }

    pub(crate) fn grammar(self) -> tree_sitter::Language {
        match self {
            Language::Rust => tree_sitter_rust::LANGUAGE.into(),
            // Its grammar accepts comments in each file.
            Language::Json | Language::JsonWithComments => tree_sitter_json::LANGUAGE.into(),
            Language::Toml => tree_sitter_toml_ng::LANGUAGE.into(),
            Language::Yaml => tree_sitter_yaml::LANGUAGE.into(),
            // Only the blocks. The text of paragraphs has an inner grammar.
            Language::Markdown => tree_sitter_md::LANGUAGE.into(),
            Language::JavaScript => tree_sitter_javascript::LANGUAGE.into(),
            Language::TypeScript => tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
            Language::Tsx => tree_sitter_typescript::LANGUAGE_TSX.into(),
            Language::Css => tree_sitter_css::LANGUAGE.into(),
            Language::Scss => tree_sitter_scss_modern::LANGUAGE.into(),
            Language::Go => tree_sitter_go::LANGUAGE.into(),
            Language::Protobuf => tree_sitter_proto::LANGUAGE.into(),
            Language::Html => tree_sitter_html::LANGUAGE.into(),
            Language::Xml => tree_sitter_xml::LANGUAGE_XML.into(),
        }
    }

    /// The kinds of nodes whose text an inner grammar parses, the inner grammar and its rules.
    pub(crate) fn inner(
        self,
    ) -> Option<(
        &'static [&'static str],
        tree_sitter::Language,
        &'static Rules,
    )> {
        match self {
            Language::Markdown => Some((
                &["inline", "pipe_table_cell"],
                markdown_inline(),
                &MARKDOWN_INLINE,
            )),
            _ => None,
        }
    }
}

/// The language of a script by the program on its first line: `#!/usr/bin/env node`.
fn script(text: &Snapshot) -> Option<Language> {
    // A minified file can have megabytes on its first line.
    let end = text.line_range(0).end.min(256);
    let line = text.text(0..text.clip(end));
    let words: Vec<&str> = line
        .strip_prefix("#!")?
        .split(|c: char| !(c.is_alphanumeric() || c == '-' || c == '_'))
        .collect();
    let has = |names: &[&str]| words.iter().any(|word| names.contains(word));
    if has(&["deno", "bun", "ts-node"]) {
        Some(Language::TypeScript)
    } else if has(&["node"]) {
        Some(Language::JavaScript)
    } else {
        None
    }
}

fn markdown_inline() -> tree_sitter::Language {
    tree_sitter_md::INLINE_LANGUAGE.into()
}

#[cfg(test)]
mod tests {
    use std::{path::Path, sync::LazyLock};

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
            Language::Markdown,
            Language::JavaScript,
            Language::TypeScript,
            Language::Tsx,
            Language::Css,
            Language::Scss,
            Language::Go,
            Language::Protobuf,
            Language::Html,
            Language::Xml,
        ] {
            Parser::new(language);
            highlight::rules(language);
        }
        LazyLock::force(&super::MARKDOWN_INLINE);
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
            ("index.d.ts", "", Some(TypeScript)),
            ("go.mod", "", None),
            ("bin/serve", "#!/usr/bin/env node\n", Some(JavaScript)),
            (
                "bin/serve",
                "#!/usr/bin/env -S ts-node --esm\n",
                Some(TypeScript),
            ),
            ("bin/serve", "#!/bin/sh\nnode x.js\n", None),
            ("serve.sh", "#!/usr/bin/env node\n", None),
            ("Info", "<?xml version=\"1.0\"?>\n<plist/>", Some(Xml)),
            ("Info", "  <?xml", None),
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
