//! Questions at a position of an open document: the checks before them, one ask again after "content modified",
//! and the places of the answers. Section 7 of `docs/specs/language-server.md`, section 2 of
//! `docs/specs/navigation.md`.

use std::{
    collections::HashMap,
    ops::Range,
    path::{Path, PathBuf},
    sync::{Arc, Weak},
    time::Instant,
};

use futures::{FutureExt, future};
use gen_lsp_types::{
    Definition, DefinitionResponse, DocumentHighlight, DocumentHighlightKind, Location,
    TextDocumentIdentifier, TextDocumentPositionParams,
};
use serde::{Serialize, de::DeserializeOwned};
use verstack_language::{Access, Answer, Ask, At, Place, Targets, Unavailable};
use verstack_text::{Snapshot, Version};

use super::{Inner, Locked, diagnostics::points};
use crate::{
    client::{Asking, Connection, Versions},
    sync::{self, Encoding, Text},
};

/// The texts that the server had when it got a question. The positions of its answer are in them.
#[derive(Clone)]
pub(super) struct Texts {
    pub(super) encoding: Encoding,
    /// The asked document.
    pub(super) asked: Snapshot,
    /// The asked place in `asked`.
    pub(super) offset: usize,
    /// The server process that got the question.
    pub(super) generation: u64,
    /// The server had loaded the project: while it loads, it can answer nothing where it knows something later.
    pub(super) loaded: bool,
    /// Each open document, the asked one too. `None`: a full text waits until the server loads, so the server has an
    /// older text that is not kept.
    open: HashMap<PathBuf, Option<Snapshot>>,
    /// To read the versions in the answer.
    pub(super) versions: Versions,
}

impl Texts {
    /// A place of the server. `None`: not a file, or an open document whose text is not known.
    fn place(&self, uri: &str, range: gen_lsp_types::Range) -> Option<Place> {
        let path = sync::path(uri)?;
        let at = match self.open.get(&path) {
            Some(Some(snapshot)) => At::Open {
                version: snapshot.version(),
                range: self.offsets(snapshot, range),
            },
            Some(None) => return None,
            None => At::Disk {
                range: points(range),
            },
        };
        Some(Place { path, at })
    }

    fn offsets(&self, snapshot: &Snapshot, range: gen_lsp_types::Range) -> Range<usize> {
        let start = sync::offset(snapshot, range.start, self.encoding);
        start..sync::offset(snapshot, range.end, self.encoding).max(start)
    }

    /// The texts of a server that has loaded, with only the asked document `/p/a.rs` open.
    #[cfg(test)]
    pub(super) fn test(encoding: Encoding, asked: &Snapshot, offset: usize) -> Self {
        Self {
            encoding,
            asked: asked.clone(),
            offset,
            generation: 1,
            loaded: true,
            open: HashMap::from([("/p/a.rs".into(), Some(asked.clone()))]),
            versions: Versions::default(),
        }
    }

    /// The text of an open document that the server had: `Some(None)` if it is not kept.
    pub(super) fn open(&self, path: &Path) -> Option<Option<&Snapshot>> {
        self.open.get(path).map(Option::as_ref)
    }

    /// A range of the server in the asked document.
    pub(super) fn asked(&self, range: gen_lsp_types::Range) -> Range<usize> {
        self.offsets(&self.asked, range)
    }
}

/// What a conversion of an answer gives.
pub(super) type Conversion<U> = Result<Converted<U>, Unavailable>;

/// An answer of the server in our types.
pub(super) struct Converted<U> {
    pub(super) value: U,
    /// For the log.
    pub(super) count: usize,
    /// Results that the conversion left out, for the log: places in an open document whose text is not known, or
    /// completion items with wrong ranges.
    pub(super) dropped: usize,
    /// False if the server said that its list is not complete, or if a place was left out.
    pub(super) complete: bool,
}

/// Asks `method` at `offset` of the open document `path`, which must be at the version of `snapshot`. Each answer
/// after an edit of that document is [`Unavailable::Outdated`]: rust-analyzer computes some answers again on the
/// newer text. If the server answers "content modified" while the document stays the same, another document
/// changed: asks again once, with the new texts of the others. A drop of the future cancels the request that runs.
pub(super) fn ask<P, T, U>(
    inner: &Arc<Inner>,
    path: &Path,
    snapshot: &Snapshot,
    offset: usize,
    method: &'static str,
    params: impl Fn(TextDocumentPositionParams, &Texts) -> P + Send + 'static,
    convert: impl Fn(T, &Texts) -> Conversion<U> + Send + Sync + 'static,
) -> Ask<U>
where
    P: Serialize + Send + 'static,
    T: DeserializeOwned + 'static,
    U: Send + 'static,
{
    let request = Request {
        path: path.to_owned(),
        version: snapshot.version(),
        offset,
        method,
        params,
        convert: Arc::new(convert),
    };
    let mut sent = match request.send(inner) {
        Ok(sent) => sent,
        Err(reason) => return future::ready(Err(reason)).boxed(),
    };
    let inner = Arc::downgrade(inner);
    async move {
        let mut again = true;
        loop {
            let answer = (&mut sent.asking).await;
            let inner = Weak::upgrade(&inner).ok_or(Unavailable::Stopped)?;
            let edited = (inner.lock().documents.get(&request.path))
                .is_none_or(|current| current.version() != request.version);
            let ms = sent.started.elapsed().as_millis();
            let converted = match answer {
                Ok(converted) if !edited => converted,
                Err(Unavailable::Outdated) if again && !edited => {
                    inner.log.event(format_args!(
                        "{method}: {ms} ms, content modified, asking again"
                    ));
                    again = false;
                    sent = request.send(&inner)?;
                    continue;
                }
                answer => {
                    let reason = answer.err().filter(|_| !edited);
                    let reason = reason.unwrap_or(Unavailable::Outdated);
                    inner
                        .log
                        .event(format_args!("{method}: {ms} ms, {reason:?}"));
                    return Err(reason);
                }
            };
            let Converted {
                value,
                count,
                dropped,
                complete,
            } = converted;
            inner
                .log
                .event(format_args!("{method}: {ms} ms, {count} results"));
            if dropped > 0 {
                inner
                    .log
                    .event(format_args!("{method}: {dropped} results left out"));
            }
            return Ok(Answer {
                version: request.version,
                value,
                complete: sent.complete && complete,
            });
        }
    }
    .boxed()
}

struct Request<F, C> {
    path: PathBuf,
    version: Version,
    offset: usize,
    method: &'static str,
    params: F,
    convert: Arc<C>,
}

struct Sent<U> {
    asking: Asking<Converted<U>>,
    started: Instant,
    complete: bool,
}

impl<F, C> Request<F, C> {
    fn send<P, T, U>(&self, inner: &Inner) -> Result<Sent<U>, Unavailable>
    where
        F: Fn(TextDocumentPositionParams, &Texts) -> P,
        C: Fn(T, &Texts) -> Conversion<U> + Send + Sync + 'static,
        P: Serialize + Send + 'static,
        T: DeserializeOwned + 'static,
        U: Send + 'static,
    {
        // The texts and the request go into the queue of the writer under one lock. Else an edit of another
        // document can go out between them, and a place gets a version that the server did not answer in.
        let locked = inner.lock();
        let (connection, texts) = state(&locked, &self.path, self.version, self.offset)?;
        let complete = texts.loaded;
        let position = TextDocumentPositionParams {
            text_document: TextDocumentIdentifier {
                uri: sync::uri(&self.path).into(),
            },
            position: sync::position(&texts.asked, self.offset, texts.encoding),
        };
        let convert = self.convert.clone();
        let params = (self.params)(position, &texts);
        let asking =
            connection.ask_with(self.method, params, move |answer| convert(answer, &texts));
        Ok(Sent {
            asking,
            started: Instant::now(),
            complete,
        })
    }
}

/// The connection and the texts of the server, if a question about `path` at `version` can go now.
fn state<'a>(
    locked: &'a Locked,
    path: &Path,
    version: Version,
    offset: usize,
) -> Result<(&'a Connection, Texts), Unavailable> {
    let Some(asked) = locked.documents.get(path) else {
        return Err(Unavailable::NotSupported);
    };
    if asked.version() != version {
        return Err(Unavailable::Outdated);
    }
    if locked.gone() {
        return Err(Unavailable::Stopped);
    }
    // The held edits would start the indexing again.
    let Some(live) =
        (locked.live.as_ref()).filter(|live| live.ready && !locked.held.contains_key(path))
    else {
        return Err(Unavailable::NotReady);
    };
    let open = (locked.documents.iter())
        .map(|(path, current)| {
            let text = match locked.held.get(path).and_then(|held| held.first()) {
                None => Some(current.clone()),
                Some(Text::Patch(edited)) => Some(edited.before.clone()),
                Some(Text::Full(_)) => None,
            };
            (path.clone(), text)
        })
        .collect();
    let texts = Texts {
        encoding: live.encoding,
        asked: asked.clone(),
        offset,
        generation: live.generation,
        loaded: locked.pullable(),
        open,
        versions: live.connection.versions(),
    };
    Ok((&live.connection, texts))
}

/// Declaration, Type Declaration and Implementation: locations, or links with the asked word.
pub(super) fn targets(answer: Option<DefinitionResponse>, texts: &Texts) -> Conversion<Targets> {
    let (asked, found) = match answer {
        None => (None, Vec::new()),
        Some(DefinitionResponse::Definition(Definition::Location(location))) => {
            (None, vec![(location.uri, location.range)])
        }
        Some(DefinitionResponse::Definition(Definition::LocationList(locations))) => {
            let found = (locations.into_iter())
                .map(|location| (location.uri, location.range))
                .collect();
            (None, found)
        }
        Some(DefinitionResponse::DefinitionLinkList(links)) => {
            let asked = links.first().and_then(|link| link.origin_selection_range);
            let found = (links.into_iter())
                .map(|link| (link.target_uri, link.target_selection_range))
                .collect();
            (asked, found)
        }
    };
    let places: Vec<Place> = (found.iter())
        .filter_map(|(uri, range)| texts.place(&uri.0, *range))
        .collect();
    let dropped = found.len() - places.len();
    Ok(Converted {
        count: places.len(),
        dropped,
        complete: dropped == 0,
        value: Targets {
            asked: asked.map(|range| texts.asked(range)),
            places,
        },
    })
}

/// Find Usages. Null means that there is no name at the position.
pub(super) fn usages(
    answer: Option<Vec<Location>>,
    texts: &Texts,
) -> Conversion<Option<Vec<Place>>> {
    let found = answer.as_ref().map_or(0, Vec::len);
    let places: Option<Vec<Place>> = answer.map(|locations| {
        (locations.iter())
            .filter_map(|location| texts.place(&location.uri.0, location.range))
            .collect()
    });
    let count = places.as_ref().map_or(0, Vec::len);
    Ok(Converted {
        value: places,
        count,
        dropped: found - count,
        complete: found == count,
    })
}

/// The usages in the asked document. A usage without a kind is text.
pub(super) fn highlights(
    answer: Option<Vec<DocumentHighlight>>,
    texts: &Texts,
) -> Conversion<Vec<(Range<usize>, Access)>> {
    let value: Vec<_> = (answer.unwrap_or_default().into_iter())
        .map(|highlight| {
            let access = match highlight.kind {
                Some(DocumentHighlightKind::Read) => Access::Read,
                Some(DocumentHighlightKind::Write) => Access::Write,
                _ => Access::Text,
            };
            (texts.asked(highlight.range), access)
        })
        .collect();
    Ok(Converted {
        count: value.len(),
        value,
        dropped: 0,
        complete: true,
    })
}

#[cfg(test)]
mod tests {
    use std::{
        io::{BufReader, PipeWriter, pipe},
        sync::mpsc,
        thread,
        time::Duration,
    };

    use futures::executor::block_on;
    use serde_json::{Value, json};
    use verstack_language::{Edited, LanguageService, Question};
    use verstack_text::{Document, Edit, Point, StepId};

    use super::*;
    use crate::{
        client::Connection,
        framing,
        server::{Events, HealthName, Live, Phase, Server, ServerStatus, test_inner},
    };

    fn range(line: u32, start: u32, end: u32) -> Value {
        json!({ "start": { "line": line, "character": start }, "end": { "line": line, "character": end } })
    }

    fn link(origin: Value, uri: &str, target: Value) -> Value {
        json!({
            "originSelectionRange": origin,
            "targetUri": uri,
            "targetRange": target,
            "targetSelectionRange": target,
        })
    }

    // Guards against places in a wrong text: in the asked document, in another open document with its own version,
    // in a file that is not open, and in a document whose text waits until the server loads. Also against UTF-16
    // columns that are read as bytes.
    #[test]
    fn places_belong_to_the_texts_of_the_server() {
        let asked = Document::new("fn größe() {}\nfn b() { größe(); }\n").snapshot();
        let mut other = Document::new("ä\n");
        let edit = Edit {
            range: 0..0,
            text: "fn c() {}\n".into(),
        };
        other.apply(vec![edit], StepId::new(), None);
        let other = other.snapshot();
        let texts = |encoding| {
            let mut texts = Texts::test(encoding, &asked, 0);
            texts.open.insert("/p/b.rs".into(), Some(other.clone()));
            texts.open.insert("/p/held.rs".into(), None);
            texts
        };
        // The asked word is the second `größe`, 7 bytes from column 9.
        let link = |uri, target| link(range(1, 9, 16), uri, target);
        let links = json!([
            link("file:///p/a.rs", range(0, 3, 10)),
            link("file:///p/b.rs", range(1, 0, 2)),
            link("file:///p/closed.rs", range(4, 2, 5)),
            link("file:///p/held.rs", range(0, 0, 1)),
        ]);
        let converted = targets(
            serde_json::from_value(links).unwrap(),
            &texts(Encoding::Utf8),
        )
        .unwrap();
        let disk = Point { line: 4, column: 2 }..Point { line: 4, column: 5 };
        let places = vec![
            Place {
                path: "/p/a.rs".into(),
                at: At::Open {
                    version: asked.version(),
                    range: 3..10,
                },
            },
            Place {
                path: "/p/b.rs".into(),
                at: At::Open {
                    version: other.version(),
                    range: 10..12,
                },
            },
            Place {
                path: "/p/closed.rs".into(),
                at: At::Disk { range: disk },
            },
        ];
        assert_eq!(converted.value.asked, Some(25..32));
        assert_eq!(converted.value.places, places);
        assert_eq!(converted.dropped, 1);
        // A server that counts in UTF-16 and gives locations without the asked word: `()` after the second `größe`.
        let location = json!([{ "uri": "file:///p/a.rs", "range": range(1, 14, 16) }]);
        let converted = targets(
            serde_json::from_value(location).unwrap(),
            &texts(Encoding::Utf16),
        )
        .unwrap();
        let at = At::Open {
            version: asked.version(),
            range: 32..34,
        };
        assert_eq!(converted.value.asked, None);
        assert_eq!(converted.value.places[0].at, at);
        // Null is no name; an empty list is a name without usages.
        let usages = |answer| usages(answer, &texts(Encoding::Utf8)).unwrap().value;
        assert_eq!(usages(None), None);
        assert_eq!(usages(Some(Vec::new())), Some(Vec::new()));
    }

    /// A mistake makes a test wait for a message that never comes: it fails after this time.
    const WAIT: Duration = Duration::from_secs(5);

    /// The other end of the pipes of a server.
    struct Fake {
        messages: mpsc::Receiver<Value>,
        output: PipeWriter,
    }

    impl Fake {
        fn read(&mut self) -> Value {
            self.messages
                .recv_timeout(WAIT)
                .expect("a message of the client")
        }

        fn answer(&mut self, request: &Value, answer: Value) {
            let mut message = json!({ "jsonrpc": "2.0", "id": request["id"] });
            message
                .as_object_mut()
                .unwrap()
                .extend(answer.as_object().unwrap().clone());
            framing::write(&mut self.output, &serde_json::to_vec(&message).unwrap()).unwrap();
        }
    }

    /// A server that has loaded, with a fake process.
    fn server() -> (Server, Fake) {
        let (client_input, output) = pipe().unwrap();
        let (input, client_output) = pipe().unwrap();
        let inner = Arc::new(test_inner());
        let events = Events {
            inner: Arc::downgrade(&inner),
            generation: 1,
        };
        let connection = Connection::new(client_input, client_output, Arc::new(events));
        connection.set_language("rust", Encoding::Utf8);
        {
            let mut locked = inner.lock();
            locked.phase = Phase::Running;
            locked.health = Some(ServerStatus {
                health: HealthName::Ok,
                quiescent: true,
                message: None,
            });
            locked.live = Some(Live {
                generation: 1,
                connection,
                ready: true,
                encoding: Encoding::Utf8,
                questions: Vec::new(),
                triggers: Vec::new(),
            });
        }
        let (sender, messages) = mpsc::channel();
        thread::spawn(move || {
            let mut input = BufReader::new(input);
            while let Ok(Some(body)) = framing::read(&mut input) {
                let _ = sender.send(serde_json::from_slice(&body).unwrap());
            }
        });
        (Server { inner }, Fake { messages, output })
    }

    // Guards against an answer for a text that changed after the question, against "content modified" that reaches
    // the person although another document changed, and against more than one ask again.
    #[test]
    fn content_modified_asks_again_once_and_an_edit_makes_the_answer_outdated() {
        let (server, mut fake) = server();
        let path = Path::new("/p/a.rs");
        let mut document = Document::new("fn a() {}\nfn b() { a(); }\n");
        let snapshot = document.snapshot();
        server.open(path, &snapshot, &snapshot);
        assert_eq!(fake.read()["method"], "textDocument/didOpen");
        let ask = || {
            let ask = server.targets(path, &snapshot, 19, Question::Declaration);
            let (sender, answer) = mpsc::channel();
            thread::spawn(move || sender.send(block_on(ask)));
            answer
        };
        let modified = json!({ "error": { "code": -32801, "message": "content modified" } });
        let found = json!({ "result": [link(range(1, 9, 10), "file:///p/a.rs", range(0, 3, 4))] });
        // Another document changed: the same request again, and its answer.
        let asking = ask();
        let first = fake.read();
        fake.answer(&first, modified.clone());
        let second = fake.read();
        assert_eq!(second["params"], first["params"]);
        fake.answer(&second, found.clone());
        let answer = asking.recv_timeout(WAIT).unwrap().unwrap();
        assert_eq!(answer.version, snapshot.version());
        assert_eq!(answer.value.asked, Some(19..20));
        assert!(answer.complete);
        // The second "content modified" reaches the caller.
        let asking = ask();
        for _ in 0..2 {
            let request = fake.read();
            fake.answer(&request, modified.clone());
        }
        let answer = asking.recv_timeout(WAIT).unwrap();
        assert_eq!(answer.unwrap_err(), Unavailable::Outdated);
        // An edit of the asked document before the answer.
        let asking = ask();
        let request = fake.read();
        let edit = Edit {
            range: 0..0,
            text: "\n".into(),
        };
        let patch = document.apply(vec![edit], StepId::new(), None);
        let edited = Edited {
            before: snapshot.clone(),
            patch,
            after: document.snapshot(),
            reload: false,
        };
        server.edit(path, &edited);
        assert_eq!(fake.read()["method"], "textDocument/didChange");
        fake.answer(&request, found);
        let answer = asking.recv_timeout(WAIT).unwrap();
        assert_eq!(answer.unwrap_err(), Unavailable::Outdated);
    }
}
