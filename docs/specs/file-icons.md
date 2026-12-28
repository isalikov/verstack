# File icons

Row D of the [roadmap](../ROADMAP.md). Each file and folder has a coloured picture in the Project tree, the tabs, the groups of Problems and Find, and the chooser. The owner chose set A, Material Icon Theme 5.41.0 [MAT], on 2026-12-28.

State: done. The code is in `crates/app/src/icons.rs`, the notices are in [`NOTICES.md`](../../NOTICES.md), and the pictures are in [`assets/file-icons/`](../../assets/file-icons/README.md). Not checked: a screen with scale 1.

Marks: **Proposal**: our decision, not a fact of another product. **Later**: not in the first step. Codes in square brackets point to "Sources".

## Purpose

A person finds a file by its picture before they read its name. The picture also tells the kind of file in a tab, in a group of results and in a row of the chooser. The pictures follow the files that Verstack understands ([languages.md](languages.md), [languages-2.md](languages-2.md), "Languages and formats" in the roadmap).

## 1. Which picture

Verstack takes the first rule that matches:

1. A folder has `material/folder.svg` when it is closed and `material/folder-open.svg` when it is open. The root folder too.
2. The full name or a name pattern, in table 1.
3. The longest extension, in table 2.
4. Else the default `material/file.svg`.

**Table 1. Full names and name patterns.** These names win over their extension.

| Name | Picture |
|---|---|
| `Cargo.toml` | `verstack/cargo-toml.svg` |
| `Cargo.lock` | `verstack/cargo-lock.svg` |
| `package.json` | `verstack/package-json.svg` |
| `Dockerfile`, `Containerfile`, `.dockerignore`, `compose.yml`, `compose.yaml`, `docker-compose.yml`, `docker-compose.yaml`; a name that starts with `Dockerfile.` or ends with `.dockerfile` | `verstack/dockerfile.svg` |
| `go.mod`, `go.work` | `verstack/go.svg` |
| `go.sum`, `go.work.sum`, `package-lock.json`, `pnpm-lock.yaml`, `bun.lock`, `bun.lockb`, `deno.lock`, `flake.lock`, `composer.lock` | `material/lock.svg` |
| `LICENSE`, `LICENCE`, `COPYING`, `UNLICENSE`, and these names with a `.` or a `-` and more text after them: `LICENSE.md`, `LICENSE-MIT`, `COPYING.LESSER` | `material/license.svg` |
| `.gitignore`, `.gitattributes`, `.gitmodules`, `.gitkeep`, `.git-blame-ignore-revs` | `material/git.svg` |
| `rust-toolchain`; `config` in a folder `.cargo` | `material/toml.svg` |
| `.babelrc`, `.swcrc` | `material/json.svg` |
| `.bashrc`, `.zshrc`, `.profile`, `.envrc` | `material/console.svg` |
| `.env`; a name that starts with `.env.`, as `.env.example`, `.env.local`, `.env.production.local`; a name that ends with `.env`, as `web.env`. Not a name with an extension of table 2, as `.env.d.ts` or `.env.json` | `material/tune.svg` |

**Table 2. Extensions.**

| Extension | Picture | Language in Verstack |
|---|---|---|
| `.rs` | `material/rust.svg` | Rust |
| `.toml` | `material/toml.svg` | TOML |
| `.json`, `.jsonc`, `.jsonl`, `.ndjson`, `.js.map`, `.css.map`, `.webmanifest`, `.har`, `.geojson` | `material/json.svg` | JSON, JSON with Comments |
| `.yaml`, `.yml` | `material/yaml.svg` | YAML |
| `.md`, `.markdown`, `.mdown`, `.mkd` | `material/markdown.svg` | Markdown |
| `.js`, `.mjs`, `.cjs` | `material/javascript.svg` | JavaScript |
| `.jsx` | `verstack/jsx.svg` | JavaScript |
| `.ts`, `.mts`, `.cts` | `material/typescript.svg` | TypeScript |
| `.tsx` | `verstack/tsx.svg` | TSX |
| `.css` | `material/css.svg` | CSS |
| `.scss`, `.sass` | `verstack/sass.svg` | SCSS; `.sass` is plain text |
| `.styl` | `material/stylus.svg` | Stylus, stage 4 |
| `.go` | `verstack/go.svg` | Go |
| `.proto` | `material/proto.svg` | protobuf |
| `.vue` | `verstack/vue.svg` | Vue, stage 4 |
| `.html`, `.htm`, `.xhtml` | `material/html.svg` | HTML |
| `.svg` | `verstack/svg.svg` | XML |
| `.xml`, `.xsd`, `.xsl`, `.xslt`, `.plist`, `.rss`, `.atom`, `.csproj`, `.props`, `.targets`, `.xaml`, `.storyboard`, `.xib`, `.iml`, `.wsdl`, `.kml`, `.gpx`, `.xlf`, `.xliff` | `material/xml.svg` | XML |
| `.png`, `.jpg`, `.jpeg`, `.gif`, `.webp`, `.avif`, `.heic`, `.bmp`, `.tif`, `.tiff`, `.ico`, `.icns` | `material/image.svg` | none |
| `.lock`, for example `yarn.lock`, `uv.lock`, `poetry.lock` | `material/lock.svg` | TOML for the last two |
| `.sh`, `.bash`, `.zsh`, `.fish` | `material/console.svg` | none |
| `.txt`, `.text`, `.log` | `material/document.svg` | plain text |

**How names match** (Proposal):

- Case does not matter for ASCII letters. `README.MD`, `dockerfile`, `License.txt` and `CARGO.TOML` match. Other letters must be equal.
- An extension starts after a dot that is not the first character. Verstack tries the longest one first. `app.js.map` matches `.js.map`; `archive.tar.gz` matches nothing and has the default picture.
- `.eslintrc.json` has the extension `.json`. `.prettierrc` has no extension.
- `.env.d.ts` and `vite-env.d.ts` have the TypeScript picture. `.env.d.ts` matches the `.env.` pattern of table 1, but its extension `.ts` is in table 2, and the row of table 1 excludes it. The same rule gives their language ([languages-3.md](languages-3.md), section 4).
- `types.d.ts` has the TypeScript picture, by `.ts`. The set has its own picture for `.d.ts`, an outline of the TypeScript square. We do not take it: the owner of the logo forbids a change of its shape [TS].
- `main.test.tsx` has our TSX picture, by `.tsx`. A mark for test files is Later.
- `tsconfig.json` has the JSON picture, by `.json`. Its language is JSON with Comments, by its full name (languages.md, section 4), but table 1 does not have it. The set has a picture for it: Later.
- The picture never needs the text of the file. `.prettierrc` and a script without an extension have the default picture, even when Verstack finds their language by the first characters. The tree shows thousands of names and does not read files for them.
- Names that Verstack opens as plain text and does not list here have the default picture: `.less`, `.svelte`, `.astro`, `.mdx`, `.textproto`, `Makefile`.

**Folders.** A loading or a failed row has no picture, as now. A picture for each folder name (`src`, `.git`, `node_modules`, `target`) is Later.

## 2. Where the pictures show

All pictures are 16 × 16 logical pixels and keep their own colours. Selection, focus and the preview tab do not change them.

| Place | Where in the row | Now |
|---|---|---|
| Project tree | after the arrow, in place of the grey icon of the kit | a grey file or folder icon |
| Tabs | at the left edge, before the marks and the name | no icon |
| Groups of Problems and Find | after the arrow, in place of the grey icon of the kit; a group of a library file too | a grey file icon |
| Chooser rows that point into a file: Show Usages, many declarations or implementations; later Search Everywhere | at the left edge, for the file of the row | no icon |

Rows of Find Action and of Show Context Actions have no file picture: they are actions. The question of New File keeps the icons of the kit: they name a kind, not a file. The menu of the tabs that do not fit: Later.

**The lock of a read-only tab** (Proposal). A tab shows the file picture, then the marks of [window.md](window.md), section 3, then the name. So the read-only tab of `Cargo.lock` shows its picture, the grey lock of 14 px and the name. The warning and the error marks go to the same place.

- The file picture stays at the left edge in each tab. The eye finds the kind of file at the same place in each tab.
- The lock does not go on top of the file picture. A lock in the corner of a 16 px picture is too small to see.
- JetBrains had a lock icon on the tab until 2021.3. It removed the icon by design in 2022.1. In the same issue, people asked for a clearer notice than the lock [IJ119701]. Verstack shows banner B3 for that (window.md, section 5).

## 3. How Verstack draws them

1. The 32 files go into the program when it builds, as the theme does. Verstack reads no picture from the disk.
2. At start, before the first window opens, `app` parses each file once. It rasterizes each one at exactly 16 and 32 device pixels with the SVG renderer of GPUI and an exact size [GP]. All 32 files took 1.1 ms on an M2 Pro, 160 KB in memory [M].
3. Each place gives the image element of GPUI, `img()`, the ready image for the scale of its window: 16 px for scale 1, 32 px for scale 2. So the first frame has all pictures, and one pixel of the image falls on one pixel of the screen.
4. If a window moves to a screen with another scale, its next frame uses the other image. macOS screens have scale 1 or 2. Other scales, for example 1.5 on Linux, are Later: rasterize once at that size when a frame first needs it.
5. Do not give `img()` a path or the bytes of an SVG. GPUI 0.3.0 then loads the image on a background thread, so the first frames show no picture [GP].
   - It also rasterizes the SVG at twice the size that the file declares. The files of the set declare boxes from 16 to 960 units, so `json.svg` becomes 1,920 pixels wide.
   - The GPU then shrinks it to 16 or 32 pixels with linear sampling and no mipmaps. Thin lines break up.
6. Do not use the one-colour way, `svg()` or the icon of the kit. It paints the shape in one colour.

## 4. Licenses and logos

**Notices.** The MIT license of the set asks that its copyright notice and text go with each copy. CC BY asks for credit, a link to the license, and a note of the changes.

- A release carries the notices file `NOTICES.md` as `Contents/Resources/NOTICES.md`. It has the text of `assets/file-icons/material/LICENSE` and the credits of the README in `assets/file-icons/`. `scripts/bundle` stops if the file is missing.
- Our ten pictures in `verstack/` have the license of Verstack, Apache-2.0. They need no notice.

**Logos that stay.** Nine pictures of the set show or follow a logo. We read the page of each owner on 2026-12-28.

| Picture | Owner | What the owner says | License of the artwork | Our reading |
|---|---|---|---|---|
| Rust, `rust.svg` | Rust Foundation | Nothing about icons in software. Use must not look official, affiliated or endorsed. A distributor must disclose a change that has no approval [RUST]. | CC BY 4.0 [RA] | Not clear. The notices disclose the change and say that Verstack is not affiliated. |
| TypeScript, `typescript.svg` | Microsoft, by the footer of the page | Do not use the logos for your application or product. Do not change their shape. Do not imply endorsement. The page does not mention file icons [TS]. | none given | Not clear. |
| JavaScript, `javascript.svg` | the logo.js project, a gift of JSConf | Use it anywhere [JS]. | MIT | Allowed. |
| CSS, `css.svg` | CSS-Next Community Group | Free to use [CSS]. | CC0 | Allowed. |
| Stylus, `stylus.svg` | the Stylus project | No rule found [STY]. | the repository is MIT; it does not name the logo | Not clear. |
| Git, `git.svg` | Software Freedom Conservancy; artwork by Jason Long | Factual references to Git with its marks need no permission [GIT]. | CC BY 3.0 | Allowed, with credit. |
| Markdown, `markdown.svg` | Dustin Curtis | Free to change. The author asks to keep the proportions and one colour [MD]. | CC0 | Allowed. |
| TOML, `toml.svg` | the TOML project | No rule found [TOML]. | the repository is MIT; it does not name the logo | Not clear. |
| HTML, `html.svg` | W3C | Free to use and to change [H5]. | CC BY 3.0 | Allowed, with credit. |

The other pictures of the set that we use show no logo. Protocol Buffers has no official logo.

**Our pictures in place of logos.** The owners of these logos do not allow a change or a free use, or their license is non-commercial: Docker [DOCK], Node.js [NODE], React [REACT], Sass [SASS], Go [GO], Vue [VUE]. The SVG logo of W3C is free, but a changed copy must stay under CC BY-SA 4.0 [SVGL]. The lead does not want that condition in our assets (decision of 2026-12-28). Our pictures use simple shapes and letters: a container, a parcel box, a tag `<J>` or `<T>`, and letter badges `SCSS`, `GO`, `VUE` and `SVG`. They have no whale, hexagon, atom, script S, gopher, speed lines, double V or flower. Their colours are near the colours that people know. `.jsx` and `.tsx` differ in the letter and in its colour, yellow or blue.

## Edges

- A name with letters other than ASCII: only its extension can match. `ФАЙЛ.RS` has the Rust picture.
- A name that ends with a dot has no extension.
- A symbolic link has the picture of its own name. A link to a folder has the folder picture.
- A file renamed on disk: its row and its tab take the picture of the new name.
- A file that Verstack cannot read keeps the picture of its name.
- A long list: the choice of a picture is a look-up in two tables. The 60 visible rows draw 60 ready images.

## Contract

- `app` owns all of it: the two tables, the images, the places of section 2.
- The choice of a picture takes the name, the name of the parent folder and whether the row is a folder. It has no GPUI types, so a test needs no window.
- One test guards against a wrong table or a broken file (Proposal). Each file parses, each table entry has a file, and these names get the picture of section 1: `Cargo.toml`, `README.MD`, `types.d.ts`, `main.test.tsx`, `.eslintrc.json`, `LICENSE-MIT`, `Dockerfile.dev`, `app.js.map`, `config` in `.cargo`, `Makefile`, `.env.local`, `.env.d.ts`, `logo.svg`.
- No other crate knows the pictures.

## Done when

Make a sample project:

```bash
mkdir -p /tmp/vsi/{.cargo,api,src,web} && cd /tmp/vsi
touch api/{api.proto,go.mod,go.sum,server.go} src/main.rs .cargo/config
touch web/{App.vue,Button.jsx,index.ts,types.d.ts,legacy.styl,main.tsx,main.test.tsx,package.json,package-lock.json,styles.css,theme.scss,tsconfig.json,util.js}
touch web/{index.html,logo.svg,vite-env.d.ts,.env.d.ts}
touch .env .env.example .env.local .envrc Info.plist .gitignore build.sh Cargo.lock Cargo.toml ci.yml Dockerfile LICENSE-MIT logo.png notes.txt README.MD rustfmt.toml schema.xyz
```

1. Run `mise run dev /tmp/vsi` and expand all folders. Each row has the picture of section 1. `README.MD` has the Markdown picture. `.env.d.ts` and `vite-env.d.ts` have the TypeScript picture, and `.env.local` has the `.env` picture.
2. The pictures match the proof picture that the owner saw, at 2x.
3. Open `main.tsx` and `Button.jsx`. Their tabs show different pictures.
4. Run `chmod 444 Cargo.lock` and open it. The tab shows the picture, the lock and the name, in this order.
5. Start Verstack with the driver, and take a screenshot as the first command. All rows have their pictures.
6. Move the window to a screen with scale 1. The pictures are sharp, with no ragged lines.
7. Open the repository of Verstack. Run Find Usages ⌥F7 on a name that several Rust files use. Each group shows the Rust picture. The groups of Problems show the picture of their file.
8. In the same repository, press ⌘B on a declaration with many usages. Each row of the chooser shows the picture of its file.
9. Run `mise run app`. `Verstack.app` contains the notices file, with the MIT text of Material Extensions and the credits for the Rust, Git and HTML5 logos.
10. The command in the README of `assets/file-icons/` prints nothing.

## Not found

- Whether the Rust Foundation, Microsoft, the Stylus project and the TOML project allow their logos as file icons in an IDE. Their pages say nothing about it.
- Whether Material Icon Theme has an approval for its versions of these logos. Its package and its README say nothing.
- A real GPUI window. The proof picture copies the drawing of section 3 without a window, with resvg 0.49.0.
- A real screen with scale 1. The 1x column of the proof is computed.

## Sources

- [MAT] Material Icon Theme 5.41.0: the npm package `material-icon-theme@5.41.0`, https://www.npmjs.com/package/material-icon-theme, sha512 `IRjOqhhqX0ELmXCVMvNcnLmvE/ARlSTfTF7OtiFQWQSMcD9F0uZSZY/5og+CphDZaIbifITHpNIOldiev7/NYw==`: `LICENSE`, `icons/`, and `dist/material-icons.json`, which lists its names and extensions. Repository: https://github.com/material-extensions/vscode-material-icon-theme.
- [GP] gpui 0.3.0: `src/elements/img.rs` (a path or bytes load as a background asset; a ready image draws at once) and `src/svg_renderer.rs` (rasterize at an exact size, or at twice the declared size).
- [M] our measurement on 2026-12-28: a scratch renderer with resvg 0.49.0, the version of GPUI 0.3.0 and of `Cargo.lock`. Median of 21 runs; it parses and rasterizes the 32 files at 16 and 32 pixels.
- [IJ119701] https://youtrack.jetbrains.com/issue/IJPL-119701: the lock icon on the tab of a read-only file, removed by design in 2022.1.
- Owners of the logos that stay: [H5] https://www.w3.org/html/logo/; [RUST] https://rustfoundation.org/policy/rust-trademark-policy/; [RA] https://github.com/rust-lang/rust-artwork/tree/master/logo; [TS] https://www.typescriptlang.org/branding/; [JS] https://github.com/voodootikigod/logo.js; [CSS] https://github.com/CSS-Next/logo.css; [STY] https://github.com/stylus/stylus; [GIT] https://git-scm.com/about/trademark, https://git-scm.com/community/logos; [MD] https://github.com/dcurtis/markdown-mark; [TOML] https://github.com/toml-lang/toml.
- Owners of the logos that we replace: [DOCK] https://www.docker.com/legal/trademark-guidelines/; [NODE] https://trademark-policy.openjsf.org/, https://nodejs.org/en/about/branding; [REACT] https://lfprojects.org/policies/trademark-policy/; [SASS] https://sass-lang.com/styleguide/brand/; [GO] https://go.dev/brand; [VUE] https://github.com/vuejs/art; [SVGL] https://www.w3.org/2009/08/svg-logos.html, section 3.
