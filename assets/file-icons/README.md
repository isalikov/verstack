# File icons

Verstack shows these pictures in the Project tree, the tabs, the groups of Problems and Find, and the chooser. [docs/specs/file-icons.md](../../docs/specs/file-icons.md) says which file gets which picture.

## `material/`: from Material Icon Theme

22 files from Material Icon Theme 5.41.0, taken unchanged from the npm package `material-icon-theme@5.41.0`. The package matched its sha512 checksum in the npm registry. MIT license, Copyright (c) 2025 Material Extensions: [material/LICENSE](material/LICENSE).

| File | For |
|---|---|
| `folder.svg`, `folder-open.svg` | a closed and an open folder |
| `file.svg` | each file that the spec does not name |
| `rust.svg`, `toml.svg`, `json.svg`, `yaml.svg`, `markdown.svg` | Rust, TOML, JSON, YAML, Markdown |
| `javascript.svg`, `typescript.svg`, `css.svg`, `stylus.svg`, `proto.svg` | JavaScript, TypeScript, CSS, Stylus, protobuf |
| `git.svg`, `license.svg`, `lock.svg` | Git files, licence files, lock files |
| `image.svg`, `console.svg`, `document.svg` | images, shell scripts, plain text |
| `html.svg`, `xml.svg`, `tune.svg` | HTML, XML, `.env` files |

Some of these pictures show the logo of another owner. Their credits:

- `rust.svg` is a changed version of the Rust logo of the Rust Foundation (CC BY, https://creativecommons.org/licenses/by/4.0/). Material Icon Theme drew it in one colour with simpler shapes. We have no approval of the Rust Foundation for this change. Verstack is not affiliated with the Rust Foundation.
- `git.svg` is a changed version of the Git logo by Jason Long (CC BY 3.0, https://creativecommons.org/licenses/by/3.0/). Material Icon Theme changed its colour. Git and the Git logo are trademarks of Software Freedom Conservancy.
- `css.svg` follows the CSS logo of the CSS-Next Community Group, and `markdown.svg` follows the Markdown mark of Dustin Curtis. Both are CC0.
- `javascript.svg` follows the JS logo of the logo.js project (MIT). `typescript.svg`, `stylus.svg` and `toml.svg` follow the logos of TypeScript, Stylus and TOML.
- `html.svg` is a changed version of the HTML5 Logo by W3C (CC BY 3.0, https://creativecommons.org/licenses/by/3.0/). Material Icon Theme drew it in one colour.

## `verstack/`: our own

10 pictures that we drew for Verstack from simple shapes, with letters as paths. They have the license of Verstack, Apache-2.0. They take the place of logos whose owners do not allow a change or a free use, or whose license is non-commercial or share-alike.

| File | For | In place of |
|---|---|---|
| `dockerfile.svg` | `Dockerfile` and Compose files | the Docker logo |
| `package-json.svg` | `package.json` | the Node.js logo |
| `jsx.svg` | `.jsx` | the React logo |
| `tsx.svg` | `.tsx` | the React logo |
| `sass.svg` | `.scss`, `.sass` | the Sass logo |
| `go.svg` | `.go`, `go.mod`, `go.work` | the Go logo |
| `vue.svg` | `.vue` | the Vue logo (CC BY-NC-SA) |
| `svg.svg` | `.svg` | the SVG logo of W3C (CC BY-SA) |
| `cargo-toml.svg` | `Cargo.toml` | the TOML picture of the set |
| `cargo-lock.svg` | `Cargo.lock` | the lock picture of the set |

## A new picture

- Use a box of 32 × 32 (`viewBox="0 0 32 32"`) and flat colours.
- Do not copy a logo. Draw shapes and letters yourself.
- Use no scripts, no links, no fonts or `<text>`, no embedded images and no data of a drawing program. Letters are paths.
- This command must print nothing:

```bash
grep -lE '<script|href|<text|font|<image|<style|style=|<metadata|<foreignObject|sodipodi|inkscape|data:' assets/file-icons/*/*.svg
```
