//! Changes in many files from the server: Show Context Actions and Rename. Sections 3, 4 and 6 of
//! `docs/specs/refactor.md`.
//!
//! A change is made for exact texts: an open document at the version that the server names, or a file on disk as
//! `project::read` gives it. Each place of the server must be a place in that text, and in Rename each edit of a
//! file on disk must touch the old name. Else the whole change is refused.

use std::{
    collections::{HashMap, HashSet},
    ops::Range,
    path::{Path, PathBuf},
    sync::{Arc, Weak},
    thread,
    time::Instant,
};

use futures::{FutureExt, channel::oneshot, future};
use gen_lsp_types::{
    CodeActionContext, CodeActionParams, CodeActionTriggerKind, Position, PrepareRenameParams,
    PrepareRenameResult, RenameParams, TextDocumentPositionParams,
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;
use verstack_language::{
    ActionKind, Annotation, Answer, Ask, Base, Change, ContextAction, FileEdit, RenameTarget, Step,
    TextEdit, Token, Unavailable,
};
use verstack_text::{Document, Snapshot, Version};

use super::{
    Inner, completion,
    questions::{self, Converted, Texts},
};
use crate::sync::{self, Encoding};

/// The only command of a server that Verstack does: Rename at the caret after the change.
pub(super) const RENAME: &str = "rust-analyzer.rename";

/// A workspace edit. Not the type of `gen_lsp_types`: it drops `insertTextFormat` of the edits of
/// `snippetTextEdit`.
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct WorkspaceEdit {
    #[serde(default)]
    changes: Option<HashMap<String, Vec<WireEdit>>>,
    #[serde(default)]
    document_changes: Option<Vec<DocumentChange>>,
    #[serde(default)]
    change_annotations: HashMap<String, WireAnnotation>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum DocumentChange {
    Edit(DocumentEdit),
    Operation(Operation),
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DocumentEdit {
    text_document: VersionedDocument,
    edits: Vec<WireEdit>,
}

#[derive(Deserialize)]
struct VersionedDocument {
    uri: String,
    /// `None`: the text on disk.
    #[serde(default)]
    version: Option<i32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireEdit {
    range: gen_lsp_types::Range,
    new_text: String,
    /// 2: a snippet.
    #[serde(default)]
    insert_text_format: Option<u8>,
    #[serde(default)]
    annotation_id: Option<String>,
}

/// The options of a create or a rename do not matter: `refactor` refuses an existing target in any case.
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
enum Operation {
    #[serde(rename_all = "camelCase")]
    Create {
        uri: String,
        #[serde(default)]
        annotation_id: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    Rename {
        old_uri: String,
        new_uri: String,
        #[serde(default)]
        annotation_id: Option<String>,
    },
    Delete {
        uri: String,
    },
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireAnnotation {
    label: String,
    #[serde(default)]
    needs_confirmation: bool,
    #[serde(default)]
    description: Option<String>,
}

#[derive(Deserialize)]
struct WireAction {
    title: String,
    #[serde(default)]
    kind: Option<String>,
    /// The extension `codeActionGroup`.
    #[serde(default)]
    group: Option<String>,
    #[serde(default)]
    edit: Option<WorkspaceEdit>,
    #[serde(default)]
    command: Option<Command>,
    #[serde(default)]
    data: Option<Value>,
    #[serde(default)]
    disabled: Option<Value>,
}

#[derive(Deserialize)]
struct Command {
    command: String,
}

/// What [`resolve_action`] needs: the action as the server gave it, with its `data`.
struct Resolvable {
    generation: u64,
    version: Version,
    action: Value,
}

/// Show Context Actions. An action that Verstack cannot do is left out: one that is only a command, has a command
/// other than Rename, is disabled, or has a change that [`change`] refuses.
pub(super) fn actions(
    inner: &Arc<Inner>,
    path: &Path,
    snapshot: &Snapshot,
    range: Range<usize>,
) -> Ask<Vec<ContextAction>> {
    let end = range.end;
    let params = move |position: TextDocumentPositionParams, texts: &Texts| CodeActionParams {
        text_document: position.text_document,
        range: gen_lsp_types::Range {
            start: position.position,
            end: sync::position(&texts.asked, end, texts.encoding),
        },
        // rust-analyzer finds the fixes of its problems itself.
        context: CodeActionContext {
            diagnostics: Vec::new(),
            only: None,
            trigger_kind: Some(CodeActionTriggerKind::Invoked),
        },
        work_done_progress_params: Default::default(),
        partial_result_params: Default::default(),
    };
    let finish = move |list: Option<Vec<Value>>, texts: Texts, root: &Path| {
        let list = list.unwrap_or_default();
        let count = list.len();
        let actions: Vec<ContextAction> = (list.into_iter())
            .filter_map(|item| action(item, &texts, root))
            .collect();
        let left = count - actions.len();
        Ok((actions, format!("{count} actions, {left} left out")))
    };
    let method = "textDocument/codeAction";
    ask_then(inner, path, snapshot, range.start, method, params, finish)
}

fn action(item: Value, texts: &Texts, root: &Path) -> Option<ContextAction> {
    // A bare command has a text in `command`, so it does not read as an action.
    let wire: WireAction = serde_json::from_value(item.clone()).ok()?;
    let foreign = (wire.command.as_ref()).is_some_and(|command| command.command != RENAME);
    if wire.disabled.is_some() || foreign {
        return None;
    }
    let change = match wire.edit {
        Some(edit) => Some(change(edit, wire.command.as_ref(), texts, root).ok()?),
        None => None,
    };
    let token = match (&change, &wire.data) {
        (None, None) => return None,
        (None, Some(_)) => Some(Token(Arc::new(Resolvable {
            generation: texts.generation,
            version: texts.asked.version(),
            action: item,
        }))),
        (Some(_), _) => None,
    };
    let kind = match wire.kind.as_deref() {
        None | Some("") => ActionKind::Generate,
        Some(kind) if kind.split('.').next() == Some("quickfix") => ActionKind::QuickFix,
        Some(kind) if kind.split('.').next() == Some("refactor") => ActionKind::Refactor,
        Some(_) => ActionKind::Other,
    };
    Some(ContextAction {
        title: wire.title,
        kind,
        group: wire.group,
        change,
        token,
    })
}

pub(super) fn resolve_action(
    inner: &Arc<Inner>,
    path: &Path,
    snapshot: &Snapshot,
    action: &ContextAction,
) -> Ask<Change> {
    let token = action.token.as_ref();
    let Some(resolvable) = token.and_then(|token| token.0.downcast_ref::<Resolvable>()) else {
        return future::ready(Err(Unavailable::NotSupported)).boxed();
    };
    let generation = inner.lock().live.as_ref().map(|live| live.generation);
    if generation != Some(resolvable.generation) || resolvable.version != snapshot.version() {
        return future::ready(Err(Unavailable::Outdated)).boxed();
    }
    let raw = resolvable.action.clone();
    let finish = |wire: WireAction, texts: Texts, root: &Path| {
        let edit = (wire.edit).ok_or_else(|| refused("The action has no change.".into()))?;
        let change = change(edit, wire.command.as_ref(), &texts, root)?;
        let summary = summary(&change);
        Ok((change, summary))
    };
    // The action holds its place, so the offset of the question does not matter.
    let method = "codeAction/resolve";
    let asked = ask_then(
        inner,
        path,
        snapshot,
        0,
        method,
        move |_, _: &_| raw.clone(),
        finish,
    );
    async move {
        match asked.await {
            // After an edit of the document.
            Err(Unavailable::Failed(reason)) if reason == "stale code action" => {
                Err(Unavailable::Outdated)
            }
            answer => answer,
        }
    }
    .boxed()
}

pub(super) fn rename_target(
    inner: &Arc<Inner>,
    path: &Path,
    snapshot: &Snapshot,
    offset: usize,
) -> Ask<Result<RenameTarget, String>> {
    let params = |position, _: &_| PrepareRenameParams {
        text_document_position_params: position,
        work_done_progress_params: Default::default(),
    };
    let convert = |answer: Option<PrepareRenameResult>, texts: &Texts| {
        let range = match answer {
            Some(PrepareRenameResult::Range(range)) => Some(range),
            Some(PrepareRenameResult::PrepareRenamePlaceholder(placeholder)) => {
                Some(placeholder.range)
            }
            Some(PrepareRenameResult::PrepareRenameDefaultBehavior(_)) | None => None,
        };
        let place = |position| sync::exact_offset(&texts.asked, position, texts.encoding);
        let value = match range {
            Some(range) => match (place(range.start), place(range.end)) {
                (Some(start), Some(end)) if start < end => Ok(RenameTarget {
                    range: start..end,
                    name: texts.asked.text(start..end).into_owned(),
                }),
                _ => Err("The server gave a name outside the text.".to_owned()),
            },
            None => Err("Nothing to rename here.".to_owned()),
        };
        Ok(Converted {
            count: value.is_ok().into(),
            value,
            dropped: 0,
            complete: true,
        })
    };
    let method = "textDocument/prepareRename";
    let asked = questions::ask(inner, path, snapshot, offset, method, params, convert);
    let inner = Arc::downgrade(inner);
    let version = snapshot.version();
    async move {
        match asked.await {
            // rust-analyzer answers an error where there is no name, and also while it loads.
            Err(Unavailable::Failed(reason)) => {
                let loaded = Weak::upgrade(&inner).is_some_and(|inner| inner.lock().pullable());
                Ok(Answer {
                    version,
                    value: Err(reason),
                    complete: loaded,
                })
            }
            answer => answer,
        }
    }
    .boxed()
}

pub(super) fn rename(
    inner: &Arc<Inner>,
    path: &Path,
    snapshot: &Snapshot,
    offset: usize,
    new_name: &str,
) -> Ask<Change> {
    let target = rename_target(inner, path, snapshot, offset);
    let inner = Arc::downgrade(inner);
    let (path, snapshot, new_name) = (path.to_owned(), snapshot.clone(), new_name.to_owned());
    async move {
        let target = target.await?;
        let name = match target.value {
            Ok(target) => target.name,
            Err(_) if !target.complete => return Err(Unavailable::NotReady),
            Err(reason) => return Err(Unavailable::Failed(reason)),
        };
        let inner = Weak::upgrade(&inner).ok_or(Unavailable::Stopped)?;
        let params = move |position, _: &_| RenameParams {
            new_name: new_name.clone(),
            text_document_position_params: position,
            work_done_progress_params: Default::default(),
        };
        let finish = move |edit: Option<WorkspaceEdit>, texts: Texts, root: &Path| {
            let change = change(edit.unwrap_or_default(), None, &texts, root)?;
            old_name(&change, &name, root)?;
            let summary = summary(&change);
            Ok((change, summary))
        };
        let method = "textDocument/rename";
        ask_then(&inner, &path, &snapshot, offset, method, params, finish).await
    }
    .boxed()
}

/// Asks `method`, then makes the value from the answer on a thread of its own, because it can read files. `finish`
/// also gives a line for the log.
fn ask_then<P, T, U>(
    inner: &Arc<Inner>,
    path: &Path,
    snapshot: &Snapshot,
    offset: usize,
    method: &'static str,
    params: impl Fn(TextDocumentPositionParams, &Texts) -> P + Send + 'static,
    finish: impl FnOnce(T, Texts, &Path) -> Result<(U, String), Unavailable> + Send + 'static,
) -> Ask<U>
where
    P: Serialize + Send + 'static,
    T: DeserializeOwned + Send + 'static,
    U: Send + 'static,
{
    let pass = |answer: T, texts: &Texts| {
        Ok(Converted {
            value: (answer, texts.clone()),
            count: 1,
            dropped: 0,
            complete: true,
        })
    };
    let asked = questions::ask(inner, path, snapshot, offset, method, params, pass);
    let (root, log) = (inner.config.root.clone(), inner.log.clone());
    async move {
        let answer = asked.await?;
        let (value, texts) = answer.value;
        let (sender, receiver) = oneshot::channel();
        let started = Instant::now();
        thread::Builder::new()
            .name("lsp change".into())
            .spawn(move || {
                let value = finish(value, texts, &root);
                let ms = started.elapsed().as_millis();
                match &value {
                    Ok((_, summary)) => log.event(format_args!("{method}: {summary}, {ms} ms")),
                    Err(reason) => log.event(format_args!("{method}: refused: {reason:?}")),
                }
                let _ = sender.send(value.map(|(value, _)| value));
            })
            .map_err(|error| Unavailable::Failed(format!("cannot start a thread: {error}")))?;
        let value = receiver.await.unwrap_or(Err(Unavailable::Stopped))?;
        Ok(Answer {
            version: answer.version,
            value,
            complete: answer.complete,
        })
    }
    .boxed()
}

fn refused(reason: String) -> Unavailable {
    Unavailable::Failed(reason)
}

/// A path for a reason that the person reads: in the project, from its folder.
fn name(path: &Path, root: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .display()
        .to_string()
}

fn summary(change: &Change) -> String {
    let (mut files, mut edits, mut disk, mut operations) = (0, 0, 0, 0);
    for step in &change.steps {
        match step {
            Step::Edit(edit) => {
                files += 1;
                edits += edit.edits().len();
                disk += usize::from(matches!(edit.base(), Base::Disk(_)));
            }
            _ => operations += 1,
        }
    }
    format!("{edits} edits in {files} files, {disk} from disk, {operations} file operations")
}

/// The change of a workspace edit. Reads the files on disk that it edits: call it on a thread of its own.
///
/// Refuses the whole change for a delete, an unknown command, two text entries of one file, an edit of a file after
/// its rename, an unknown annotation, a place outside its text, and a file that cannot be read. A version that is not
/// the one of the text that the server had makes it [`Unavailable::Outdated`].
fn change(
    edit: WorkspaceEdit,
    command: Option<&Command>,
    texts: &Texts,
    root: &Path,
) -> Result<Change, Unavailable> {
    if let Some(command) = command.filter(|command| command.command != RENAME) {
        return Err(refused(format!(
            "The change needs the command {}, which Verstack does not know.",
            command.command
        )));
    }
    let entries = match (edit.document_changes, edit.changes) {
        (Some(changes), _) => changes,
        // Without versions: each file counts as the text on disk.
        (None, Some(changes)) => {
            let mut changes: Vec<_> = changes.into_iter().collect();
            changes.sort_by(|a, b| a.0.cmp(&b.0));
            (changes.into_iter())
                .map(|(uri, edits)| {
                    DocumentChange::Edit(DocumentEdit {
                        text_document: VersionedDocument { uri, version: None },
                        edits,
                    })
                })
                .collect()
        }
        (None, None) => Vec::new(),
    };
    let mut annotations: HashMap<String, Arc<Annotation>> = HashMap::new();
    let mut annotation = |id: Option<String>| -> Result<Option<Arc<Annotation>>, Unavailable> {
        let Some(id) = id else {
            return Ok(None);
        };
        if let Some(known) = annotations.get(&id) {
            return Ok(Some(known.clone()));
        }
        let wire = (edit.change_annotations.get(&id))
            .ok_or_else(|| refused(format!("An edit names the unknown annotation {id}.")))?;
        let made = Arc::new(Annotation {
            label: wire.label.clone(),
            description: wire.description.clone(),
            needs_confirmation: wire.needs_confirmation,
        });
        annotations.insert(id, made.clone());
        Ok(Some(made))
    };
    let to_path = |uri: &str| {
        sync::path(uri)
            .ok_or_else(|| refused(format!("The change names {uri}, which is not a file.")))
    };
    let mut steps = Vec::new();
    let mut edited = HashSet::new();
    let mut renamed: Vec<PathBuf> = Vec::new();
    for entry in entries {
        let entry = match entry {
            DocumentChange::Operation(Operation::Create { uri, annotation_id }) => {
                steps.push(Step::Create {
                    path: to_path(&uri)?,
                    text: String::new(),
                    annotation: annotation(annotation_id)?,
                });
                continue;
            }
            DocumentChange::Operation(Operation::Rename {
                old_uri,
                new_uri,
                annotation_id,
            }) => {
                let (from, to) = (to_path(&old_uri)?, to_path(&new_uri)?);
                renamed.extend([from.clone(), to.clone()]);
                steps.push(Step::Rename {
                    from,
                    to,
                    annotation: annotation(annotation_id)?,
                });
                continue;
            }
            DocumentChange::Operation(Operation::Delete { uri }) => {
                let file = name(&to_path(&uri)?, root);
                return Err(refused(format!(
                    "The change deletes {file}. Verstack does not delete files."
                )));
            }
            DocumentChange::Edit(entry) => entry,
        };
        let path = to_path(&entry.text_document.uri)?;
        let file = name(&path, root);
        if !edited.insert(path.clone()) {
            return Err(refused(format!("The change has two entries for {file}.")));
        }
        // rust-analyzer sends the edits before the renames.
        if renamed.iter().any(|renamed| path.starts_with(renamed)) {
            return Err(refused(format!(
                "The change edits {file} after a rename of it."
            )));
        }
        let wire: Vec<(WireEdit, Option<Arc<Annotation>>)> = (entry.edits.into_iter())
            .map(|edit| {
                let id = edit.annotation_id.clone();
                Ok((edit, annotation(id)?))
            })
            .collect::<Result<_, Unavailable>>()?;
        let outside = || {
            refused(format!(
                "{file} changed after the server read it. Try again."
            ))
        };
        // A file that the change creates: the edits make its text.
        let created = steps.iter_mut().find_map(|step| match step {
            Step::Create {
                path: new, text, ..
            } if *new == path => Some(text),
            _ => None,
        });
        if let Some(text) = created {
            let empty = Document::new("").snapshot();
            let edits = text_edits(&empty, 0, wire, texts.encoding).ok_or_else(outside)?;
            for edit in edits.iter().rev() {
                text.insert_str(0, &edit.text);
            }
            continue;
        }
        let (base, snapshot, bom) = match entry.text_document.version {
            Some(number) => {
                let Some(Some(snapshot)) = texts.open(&path) else {
                    return Err(Unavailable::Outdated);
                };
                if texts.versions.of(&sync::uri(&path), number) != Some(snapshot.version()) {
                    return Err(Unavailable::Outdated);
                }
                (Base::Open(snapshot.clone()), snapshot.clone(), 0)
            }
            None => {
                let read = verstack_project::read(&path)
                    .map_err(|error| refused(format!("Cannot read {file}: {error:?}.")))?;
                let snapshot = Document::new(&read.text).snapshot();
                // rust-analyzer counts the BOM in the first line. `project::read` removes it.
                let bom = match (read.format.bom, texts.encoding) {
                    (false, _) => 0,
                    (true, Encoding::Utf8) => '\u{feff}'.len_utf8(),
                    (true, Encoding::Utf16) => '\u{feff}'.len_utf16(),
                };
                (Base::Disk(Arc::new(read)), snapshot, bom)
            }
        };
        let edits = text_edits(&snapshot, bom, wire, texts.encoding).ok_or_else(outside)?;
        let edit = FileEdit::new(path, base, edits).map_err(|_| outside())?;
        steps.push(Step::Edit(edit));
    }
    Ok(Change {
        steps,
        rename_at_caret: command.is_some(),
    })
}

/// The edits in bytes of `snapshot`, sorted. `None` if a place is not in the text. `bom` is the length of a BOM that
/// the server counted in the first line and the text does not have.
fn text_edits(
    snapshot: &Snapshot,
    bom: usize,
    wire: Vec<(WireEdit, Option<Arc<Annotation>>)>,
    encoding: Encoding,
) -> Option<Vec<TextEdit>> {
    let place = |position: Position| {
        let character = match position.line {
            0 => position.character.checked_sub(bom as u32)?,
            _ => position.character,
        };
        let position = Position {
            line: position.line,
            character,
        };
        sync::exact_offset(snapshot, position, encoding)
    };
    let cr = (snapshot.chunks(0..snapshot.len())).any(|chunk| chunk.contains('\r'));
    let mut edits = Vec::with_capacity(wire.len());
    for (edit, annotation) in wire {
        let (start, end) = (place(edit.range.start)?, place(edit.range.end)?);
        if end < start {
            return None;
        }
        // The line breaks of the document. rust-analyzer gives `\r\n` for a file with them, and the text of
        // `project::read` has `\n` there.
        let new_text = if cr {
            edit.new_text
        } else {
            edit.new_text.replace("\r\n", "\n")
        };
        let (text, stops) = match edit.insert_text_format {
            Some(2) => completion::snippet(&new_text),
            _ => (new_text, Vec::new()),
        };
        edits.push(TextEdit {
            range: start..end,
            text,
            stops,
            annotation,
        });
    }
    // Stable: insertions at one place keep their order, and they come before a range that starts there.
    edits.sort_by_key(|edit| (edit.range.start, edit.range.end));
    Some(edits)
}

/// The proof that the server had the text of each file on disk that a rename edits: each edit replaces the old name,
/// or inserts next to it, as `S { px: x }` and `x: y2` for fields. `r#` and the `'` of a lifetime do not count.
/// A rename of `self` also changes the calls `v.get(` to `S::get(&v`: in a file on disk it is refused, and the
/// reason tells the person to open the file.
fn old_name(change: &Change, name: &str, root: &Path) -> Result<(), Unavailable> {
    let bare = |text: &str| {
        let text = text.strip_prefix('\'').unwrap_or(text);
        text.strip_prefix("r#").unwrap_or(text).to_owned()
    };
    let name = bare(name);
    let word = |c: char| c.is_alphanumeric() || c == '_';
    let starts = |text: &str| {
        let text = text.strip_prefix("r#").unwrap_or(text);
        (text.strip_prefix(name.as_str())).is_some_and(|rest| !rest.starts_with(word))
    };
    let ends =
        |text: &str| (text.strip_suffix(name.as_str())).is_some_and(|rest| !rest.ends_with(word));
    for step in &change.steps {
        let Step::Edit(edit) = step else {
            continue;
        };
        let Base::Disk(file) = edit.base() else {
            continue;
        };
        let text = &file.text;
        let touches = |edit: &TextEdit| match edit.range.is_empty() {
            true => ends(&text[..edit.range.start]) || starts(&text[edit.range.start..]),
            false => bare(&text[edit.range.clone()]) == name,
        };
        if !edit.edits().iter().all(touches) {
            let file = self::name(edit.path(), root);
            return Err(refused(format!(
                "The server changes more than the name in {file}, a file that is not open. \
                 The server can have an older text of it. Open {file} and try again."
            )));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn edit(line: u32, start: u32, end: u32, text: &str) -> Value {
        let at = |character| json!({ "line": line, "character": character });
        json!({ "range": { "start": at(start), "end": at(end) }, "newText": text })
    }

    fn file(uri: &str, version: Option<i32>, edits: Vec<Value>) -> Value {
        json!({ "textDocument": { "uri": uri, "version": version }, "edits": edits })
    }

    /// The texts of the files after the change, in the order of the change.
    fn texts_after(change: &Change) -> Vec<String> {
        let apply = |mut text: String, edits: &[TextEdit]| {
            for edit in edits.iter().rev() {
                text.replace_range(edit.range.clone(), &edit.text);
            }
            text
        };
        (change.steps.iter())
            .filter_map(|step| match step {
                Step::Edit(edit) => Some(match edit.base() {
                    Base::Open(snapshot) => {
                        apply(snapshot.text(0..snapshot.len()).into(), edit.edits())
                    }
                    Base::Disk(file) => apply(file.text.clone(), edit.edits()),
                }),
                Step::Create { text, .. } => Some(text.clone()),
                Step::Rename { .. } => None,
            })
            .collect()
    }

    #[test]
    fn a_workspace_edit_becomes_a_change_of_the_texts_that_the_server_had() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let disk = |name: &str, text: &str| {
            std::fs::write(root.join(name), text).unwrap();
            sync::uri(&root.join(name))
        };
        // As rust-analyzer gives them: the BOM counts in the first line, a lone `\r` breaks no line, and a file
        // with `\r\n` gets `\r\n` in new lines.
        let crlf = disk("crlf.rs", "fn c() {\r\n    crate::target();\r\n}\r\n");
        let bom = disk("bom.rs", "\u{feff}pub fn b() { crate::target(); }\n");
        let lone = disk("lone.rs", "// a\rb\npub fn l() { crate::target(); }\n");
        let (new, old, renamed) = (
            sync::uri(&root.join("new.rs")),
            disk("m.rs", ""),
            sync::uri(&root.join("n.rs")),
        );
        let snapshot = Document::new("fn target() {}\nfn main() { target(); }\n").snapshot();
        let texts = Texts::test(Encoding::Utf8, &snapshot, 0);
        let open = sync::uri(Path::new("/p/a.rs"));
        texts
            .versions
            .add(&open.as_str().into(), 2, snapshot.version());
        let snippet = json!({ "range": edit(1, 12, 18, "")["range"], "newText": "$0aim", "insertTextFormat": 2 });
        let changes = |version: i32, last: Value| {
            json!({
                "documentChanges": [
                    file(&crlf, None, vec![edit(1, 11, 17, "aim"), edit(2, 1, 1, "\r\nfn d() {}")]),
                    file(&bom, None, vec![edit(0, 23, 29, "aim")]),
                    file(&lone, None, vec![edit(1, 20, 26, "aim")]),
                    { "kind": "create", "uri": new },
                    file(&new, None, vec![edit(0, 0, 0, "pub fn i() {}\n")]),
                    file(&open, Some(version), vec![edit(0, 3, 9, "aim"), snippet.clone()]),
                    last,
                ],
                "changeAnnotations": {
                    "a": { "label": "Rename file", "needsConfirmation": true },
                    "b": { "label": "Edit outside of the workspace", "needsConfirmation": true },
                },
            })
        };
        let rename =
            json!({ "kind": "rename", "oldUri": old, "newUri": renamed, "annotationId": "a" });
        let convert = |edit: Value, command: &str| {
            let command = Command {
                command: command.into(),
            };
            change(
                serde_json::from_value(edit).unwrap(),
                Some(&command),
                &texts,
                &root,
            )
        };

        let change = convert(changes(2, rename.clone()), RENAME).unwrap();
        assert_eq!(
            texts_after(&change),
            [
                "fn c() {\n    crate::aim();\n}\nfn d() {}\n",
                "pub fn b() { crate::aim(); }\n",
                "// a\rb\npub fn l() { crate::aim(); }\n",
                "pub fn i() {}\n",
                "fn aim() {}\nfn main() { aim(); }\n",
            ]
        );
        let Step::Edit(open_edit) = &change.steps[4] else {
            panic!("{:?}", change.steps[4])
        };
        assert_eq!(open_edit.edits()[1].stops, vec![0..0]);
        let Step::Rename {
            annotation: Some(annotation),
            ..
        } = &change.steps[5]
        else {
            panic!()
        };
        assert!(annotation.needs_confirmation && change.rename_at_caret);

        // Never edits for another text, and never a part of the change.
        assert!(matches!(
            convert(changes(3, rename.clone()), RENAME),
            Err(Unavailable::Outdated)
        ));
        let delete = json!({ "kind": "delete", "uri": old });
        assert!(
            matches!(convert(changes(2, delete), RENAME), Err(Unavailable::Failed(reason)) if reason.contains("m.rs"))
        );
        assert!(matches!(
            convert(changes(2, rename), "rust-analyzer.runSingle"),
            Err(Unavailable::Failed(_))
        ));
    }

    #[test]
    fn a_rename_in_a_file_on_disk_changes_only_the_old_name() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let path = root.join("f.rs");
        let text =
            "struct S { x: i32 }\nfn make(x: i32) -> S { S { x } }\nfn r#match<'a>(v: &'a S) {}\n";
        std::fs::write(&path, text).unwrap();
        let snapshot = Document::new("").snapshot();
        let texts = Texts::test(Encoding::Utf8, &snapshot, 0);
        // What rust-analyzer sends, and two edits of a file that changed after it read the file.
        let cases = [
            (
                "x",
                vec![edit(0, 11, 12, "px"), edit(1, 27, 27, "px: ")],
                true,
            ),
            (
                "x",
                vec![edit(1, 8, 9, "y2"), edit(1, 28, 28, ": y2")],
                true,
            ),
            ("r#match", vec![edit(2, 3, 10, "fit")], true),
            (
                "a",
                vec![edit(2, 11, 13, "'b"), edit(2, 19, 21, "'b")],
                true,
            ),
            ("x", vec![edit(0, 14, 17, "px")], false),
            ("x", vec![edit(0, 0, 0, "px")], false),
        ];
        for (name, edits, good) in cases {
            let edit = json!({ "documentChanges": [file(&sync::uri(&path), None, edits.clone())] });
            let change =
                change(serde_json::from_value(edit).unwrap(), None, &texts, &root).unwrap();
            assert_eq!(
                old_name(&change, name, &root).is_ok(),
                good,
                "{name} {edits:?}"
            );
        }
    }
}
