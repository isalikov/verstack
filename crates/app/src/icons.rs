//! File icons: `docs/specs/file-icons.md`. Section 1 chooses a picture by the name, with no GPUI types; section 3
//! draws the pictures, ready at start for each scale of a screen.

use std::{borrow::Cow, collections::HashMap, path::Path, sync::Arc};

use gpui_kit::*;

/// The files of `assets/file-icons/`, in the program.
macro_rules! files {
    ($($path:literal),* $(,)?) => {
        &[$(($path, include_bytes!(concat!("../../../assets/file-icons/", $path)))),*]
    };
}

const FILES: &[(&str, &[u8])] = files![
    "material/console.svg",
    "material/css.svg",
    "material/document.svg",
    "material/file.svg",
    "material/folder-open.svg",
    "material/folder.svg",
    "material/git.svg",
    "material/html.svg",
    "material/image.svg",
    "material/javascript.svg",
    "material/json.svg",
    "material/license.svg",
    "material/lock.svg",
    "material/markdown.svg",
    "material/proto.svg",
    "material/rust.svg",
    "material/stylus.svg",
    "material/toml.svg",
    "material/tune.svg",
    "material/typescript.svg",
    "material/xml.svg",
    "material/yaml.svg",
    "verstack/cargo-lock.svg",
    "verstack/cargo-toml.svg",
    "verstack/dockerfile.svg",
    "verstack/go.svg",
    "verstack/jsx.svg",
    "verstack/package-json.svg",
    "verstack/sass.svg",
    "verstack/svg.svg",
    "verstack/tsx.svg",
    "verstack/vue.svg",
];

/// A rule of table 1, on the name in ASCII lower case.
enum Name {
    Is(&'static str),
    Starts(&'static str),
    Ends(&'static str),
}

use Name::{Ends, Is, Starts};

/// Table 1 without its two rules that need more than the name: `config` in `.cargo`, and `.env`.
const NAMES: &[(&[Name], &str)] = &[
    (&[Is("cargo.toml")], "verstack/cargo-toml.svg"),
    (&[Is("cargo.lock")], "verstack/cargo-lock.svg"),
    (&[Is("package.json")], "verstack/package-json.svg"),
    (
        &[
            Is("dockerfile"),
            Is("containerfile"),
            Is(".dockerignore"),
            Is("compose.yml"),
            Is("compose.yaml"),
            Is("docker-compose.yml"),
            Is("docker-compose.yaml"),
            Starts("dockerfile."),
            Ends(".dockerfile"),
        ],
        "verstack/dockerfile.svg",
    ),
    (&[Is("go.mod"), Is("go.work")], "verstack/go.svg"),
    (
        &[
            Is("go.sum"),
            Is("go.work.sum"),
            Is("package-lock.json"),
            Is("pnpm-lock.yaml"),
            Is("bun.lock"),
            Is("bun.lockb"),
            Is("deno.lock"),
            Is("flake.lock"),
            Is("composer.lock"),
        ],
        "material/lock.svg",
    ),
    (
        &[
            Is("license"),
            Is("licence"),
            Is("copying"),
            Is("unlicense"),
            Starts("license."),
            Starts("license-"),
            Starts("licence."),
            Starts("licence-"),
            Starts("copying."),
            Starts("copying-"),
            Starts("unlicense."),
            Starts("unlicense-"),
        ],
        "material/license.svg",
    ),
    (
        &[
            Is(".gitignore"),
            Is(".gitattributes"),
            Is(".gitmodules"),
            Is(".gitkeep"),
            Is(".git-blame-ignore-revs"),
        ],
        "material/git.svg",
    ),
    (&[Is("rust-toolchain")], "material/toml.svg"),
    (&[Is(".babelrc"), Is(".swcrc")], "material/json.svg"),
    (
        &[Is(".bashrc"), Is(".zshrc"), Is(".profile"), Is(".envrc")],
        "material/console.svg",
    ),
];

/// Table 2, longest extension first.
const EXTENSIONS: &[(&[&str], &str)] = &[
    (&[".rs"], "material/rust.svg"),
    (&[".toml"], "material/toml.svg"),
    (
        &[
            ".json",
            ".jsonc",
            ".jsonl",
            ".ndjson",
            ".js.map",
            ".css.map",
            ".webmanifest",
            ".har",
            ".geojson",
        ],
        "material/json.svg",
    ),
    (&[".yaml", ".yml"], "material/yaml.svg"),
    (
        &[".md", ".markdown", ".mdown", ".mkd"],
        "material/markdown.svg",
    ),
    (&[".js", ".mjs", ".cjs"], "material/javascript.svg"),
    (&[".jsx"], "verstack/jsx.svg"),
    (&[".ts", ".mts", ".cts"], "material/typescript.svg"),
    (&[".tsx"], "verstack/tsx.svg"),
    (&[".css"], "material/css.svg"),
    (&[".scss", ".sass"], "verstack/sass.svg"),
    (&[".styl"], "material/stylus.svg"),
    (&[".go"], "verstack/go.svg"),
    (&[".proto"], "material/proto.svg"),
    (&[".vue"], "verstack/vue.svg"),
    (&[".html", ".htm", ".xhtml"], "material/html.svg"),
    (&[".svg"], "verstack/svg.svg"),
    (
        &[
            ".xml",
            ".xsd",
            ".xsl",
            ".xslt",
            ".plist",
            ".rss",
            ".atom",
            ".csproj",
            ".props",
            ".targets",
            ".xaml",
            ".storyboard",
            ".xib",
            ".iml",
            ".wsdl",
            ".kml",
            ".gpx",
            ".xlf",
            ".xliff",
        ],
        "material/xml.svg",
    ),
    (
        &[
            ".png", ".jpg", ".jpeg", ".gif", ".webp", ".avif", ".heic", ".bmp", ".tif", ".tiff",
            ".ico", ".icns",
        ],
        "material/image.svg",
    ),
    (&[".lock"], "material/lock.svg"),
    (&[".sh", ".bash", ".zsh", ".fish"], "material/console.svg"),
    (&[".txt", ".text", ".log"], "material/document.svg"),
];

const FILE: &str = "material/file.svg";

/// The picture of a folder: rule 1.
pub fn folder(open: bool) -> &'static str {
    match open {
        true => "material/folder-open.svg",
        false => "material/folder.svg",
    }
}

/// The picture of a file, by its name and the name of its folder: rules 2 to 4.
pub fn file(name: &str, parent: &str) -> &'static str {
    let name = name.to_ascii_lowercase();
    let extension = extension(&name);
    let named = NAMES.iter().find(|(rules, _)| {
        rules.iter().any(|rule| match rule {
            Is(is) => name == *is,
            Starts(start) => name.starts_with(start) && name.len() > start.len(),
            Ends(end) => name.ends_with(end) && name.len() > end.len(),
        })
    });
    if let Some((_, picture)) = named {
        return picture;
    }
    if name == "config" && parent.eq_ignore_ascii_case(".cargo") {
        return "material/toml.svg";
    }
    // `.env.d.ts` has an extension of table 2, so it is no `.env` file.
    let env = name == ".env" || name.starts_with(".env.") || name.ends_with(".env");
    if env && extension.is_none() {
        return "material/tune.svg";
    }
    extension.unwrap_or(FILE)
}

/// The picture of the longest extension of table 2. An extension starts after a dot that is not the first character.
fn extension(name: &str) -> Option<&'static str> {
    let mut dots = (name.char_indices().skip(1)).filter(|(_, char)| *char == '.');
    dots.find_map(|(ix, _)| {
        let extension = &name[ix..];
        EXTENSIONS
            .iter()
            .find(|(extensions, _)| extensions.contains(&extension))
            .map(|(_, picture)| *picture)
    })
}

/// The picture of the file at the end of `path`.
pub fn of_path(path: &Path) -> &'static str {
    let parent = path.parent().unwrap_or(Path::new(""));
    file(&name(path), &name(parent))
}

fn name(path: &Path) -> Cow<'_, str> {
    path.file_name().unwrap_or_default().to_string_lossy()
}

/// The pictures at 16 and 32 device pixels: section 3.
struct Images(HashMap<&'static str, [Arc<RenderImage>; 2]>);

impl Global for Images {}

/// Parses and rasterizes the pictures once, before the first window opens.
pub fn init(cx: &mut App) {
    let renderer = cx.svg_renderer();
    let images = FILES.iter().filter_map(|(path, bytes)| {
        let svg = (renderer.parse_svg(bytes))
            .inspect_err(|error| log::error!("The file icon {path} cannot be read: {error}"))
            .ok()?;
        let at = |pixels| {
            let exact = SvgSize::ExactSize(size(DevicePixels(pixels), DevicePixels(pixels)));
            renderer.render_parsed(&svg, exact).ok()
        };
        Some((*path, [at(16)?, at(32)?]))
    });
    cx.set_global(Images(images.collect()));
}

/// The picture, 16 × 16 logical pixels in its own colours. Each frame takes the image for the scale of its window, so
/// one pixel of the image falls on one pixel of the screen. Scales other than 1 and 2 are Later.
pub fn image(picture: &'static str) -> Img {
    let ready = move |window: &mut Window, cx: &mut App| {
        let images = cx.try_global::<Images>()?.0.get(picture)?;
        Some(Ok(images[usize::from(window.scale_factor() > 1.)].clone()))
    };
    img(ImageSource::Custom(Arc::new(ready)))
        .size_4()
        .flex_none()
}

#[cfg(test)]
mod tests {
    use gpui_kit::TestAppContext;

    use super::{EXTENSIONS, FILE, FILES, Images, NAMES, file, folder, init};

    /// Section "Contract". The mistakes: a file that does not parse, a table entry without its file, or a rule that
    /// gives a name the wrong picture.
    #[test]
    fn each_name_gets_the_picture_of_the_spec() {
        let cx = TestAppContext::single();
        cx.update(init);
        cx.read(|cx| assert_eq!(cx.global::<Images>().0.len(), FILES.len()));
        let pictures = (NAMES.iter().map(|(_, picture)| *picture))
            .chain(EXTENSIONS.iter().map(|(_, picture)| *picture))
            .chain([FILE, folder(true), folder(false)]);
        for picture in pictures {
            assert!(FILES.iter().any(|(path, _)| *path == picture), "{picture}");
        }
        let names = [
            ("Cargo.toml", "", "verstack/cargo-toml.svg"),
            ("README.MD", "", "material/markdown.svg"),
            ("types.d.ts", "", "material/typescript.svg"),
            ("main.test.tsx", "", "verstack/tsx.svg"),
            (".eslintrc.json", "", "material/json.svg"),
            ("LICENSE-MIT", "", "material/license.svg"),
            ("Dockerfile.dev", "", "verstack/dockerfile.svg"),
            ("app.js.map", "", "material/json.svg"),
            ("config", ".cargo", "material/toml.svg"),
            ("config", "src", FILE),
            ("Makefile", "", FILE),
            (".env.local", "", "material/tune.svg"),
            (".env.d.ts", "", "material/typescript.svg"),
            ("logo.svg", "", "verstack/svg.svg"),
        ];
        for (name, parent, picture) in names {
            assert_eq!(file(name, parent), picture, "{parent}/{name}");
        }
    }
}
