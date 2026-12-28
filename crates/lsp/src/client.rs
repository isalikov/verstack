//! A client of one server over any pair of streams: ids, answers, cancel, requests of the server, and one ordered
//! queue for all outgoing messages.
//!
//! Two threads block on the streams. The reader always reads, also while the writer waits for the server, so a
//! server that writes much and reads little cannot stop both sides.

use std::{
    collections::{HashMap, VecDeque},
    future::Future,
    io::{BufReader, Read, Write},
    mem,
    pin::Pin,
    sync::{Arc, Condvar, Mutex, MutexGuard, Weak},
    task::{Context, Poll},
    thread,
    time::{Duration, Instant},
};

use futures::channel::oneshot;
use gen_lsp_types::{
    CancelParams, DidChangeTextDocumentParams, DidCloseTextDocumentParams,
    DidOpenTextDocumentParams, LanguageKind, TextDocumentIdentifier, TextDocumentItem,
    VersionedTextDocumentIdentifier, json_rpc::Id,
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, value::RawValue};
use verstack_language::Unavailable;
use verstack_text::{Snapshot, Version};

use crate::{
    framing,
    sync::{self, Encoding, Text},
};

/// If the queue holds more, the changes of each document become one change with the full text.
const MAX_QUEUE: usize = 64 << 20;

/// What the owner of a connection does with the messages of the server. It runs on the reader thread.
pub(crate) trait Handler: Send + Sync {
    /// The answer to a request of the server: a result, or the code and text of an error.
    fn request(&self, method: &str, params: Option<&RawValue>) -> Result<Value, (i64, String)>;
    fn notification(&self, method: &str, params: Option<&RawValue>);
    /// The connection ended. It comes once.
    fn ended(&self, reason: &str);
}

/// The answer to one request of ours. It runs on the reader thread, or where the connection ends.
type Done = Box<dyn FnOnce(Result<&RawValue, Unavailable>) + Send>;
type Body = Box<dyn FnOnce() -> Vec<u8> + Send>;

#[derive(Clone)]
pub(crate) struct Connection {
    shared: Arc<Shared>,
}

struct Shared {
    queue: Mutex<Queue>,
    wake: Condvar,
    handler: Arc<dyn Handler>,
    versions: Versions,
}

type Pairs = HashMap<Arc<str>, VecDeque<(i32, Version)>>;

/// The pairs of the number that LSP gives a text of an open document and our [`Version`] of that text, so that a
/// version in a message of the server finds its text. The writer adds a pair when it sends the text.
#[derive(Clone, Default)]
pub(crate) struct Versions(Arc<Mutex<Pairs>>);

impl Versions {
    /// Pairs for each document. An answer for an older text is old in any case.
    const KEEP: usize = 1_000;

    /// Our version of the text that has `number` in the document `uri`.
    pub(crate) fn of(&self, uri: &str, number: i32) -> Option<Version> {
        let pairs = self.lock();
        let pairs = pairs.get(uri)?;
        (pairs.iter()).find_map(|&(n, version)| (n == number).then_some(version))
    }

    pub(crate) fn add(&self, uri: &Arc<str>, number: i32, version: Version) {
        let mut pairs = self.lock();
        let pairs = pairs.entry(uri.clone()).or_default();
        if number == 1 {
            pairs.clear();
        }
        if pairs.len() == Self::KEEP {
            pairs.pop_front();
        }
        pairs.push_back((number, version));
    }

    fn forget(&self, uri: &str) {
        self.lock().remove(uri);
    }

    fn lock(&self) -> MutexGuard<'_, Pairs> {
        self.0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

struct Queue {
    entries: VecDeque<Entry>,
    bytes: usize,
    pending: HashMap<i64, Pending>,
    next_id: i64,
    encoding: Encoding,
    language: LanguageKind,
    /// The writer writes what is queued, then closes its stream.
    closing: bool,
    /// Nothing more goes out, and no answer comes.
    ended: bool,
    writing_since: Option<Instant>,
    last_received: Instant,
}

struct Pending {
    done: Done,
    sent: Option<Instant>,
}

enum Entry {
    Message { id: Option<i64>, body: Body },
    Open { uri: Arc<str>, snapshot: Snapshot },
    Change { uri: Arc<str>, text: Text },
    Close { uri: Arc<str> },
}

impl Entry {
    /// About the size of its JSON.
    fn size(&self) -> usize {
        match self {
            Entry::Message { .. } | Entry::Close { .. } => 200,
            Entry::Open { snapshot, .. } => snapshot.len(),
            Entry::Change {
                text: Text::Full(snapshot),
                ..
            } => snapshot.len(),
            Entry::Change {
                text: Text::Patch(edited),
                ..
            } => (edited.patch.hunks.iter())
                .map(|hunk| hunk.new.len() + 100)
                .sum(),
        }
    }
}

impl Queue {
    fn push(&mut self, entry: Entry) {
        self.bytes += entry.size();
        self.entries.push_back(entry);
        if self.bytes > MAX_QUEUE {
            self.collapse();
        }
    }

    /// In each run of changes, the changes of one document become one change with its newest full text, at the
    /// place of the first one. A run ends at any other message, so a request still sees the version it names.
    fn collapse(&mut self) {
        let mut entries = VecDeque::with_capacity(self.entries.len());
        let mut run: Vec<(Arc<str>, usize)> = Vec::new();
        for entry in mem::take(&mut self.entries) {
            match entry {
                Entry::Change { uri, text } => {
                    let full = Entry::Change {
                        uri: uri.clone(),
                        text: Text::Full(text.after().clone()),
                    };
                    match run.iter().find(|(u, _)| *u == uri) {
                        Some(&(_, i)) => entries[i] = full,
                        None => {
                            run.push((uri, entries.len()));
                            entries.push_back(full);
                        }
                    }
                }
                other => {
                    run.clear();
                    entries.push_back(other);
                }
            }
        }
        self.bytes = entries.iter().map(Entry::size).sum();
        self.entries = entries;
    }

    /// The next entry. The changes of a document that follow it in the same run go with it.
    fn pop(&mut self) -> Option<(Entry, Vec<Text>)> {
        let entry = self.entries.pop_front()?;
        self.bytes -= entry.size();
        let mut more = Vec::new();
        if let Entry::Change { uri, .. } = &entry {
            let mut i = 0;
            while let Some(Entry::Change { uri: other, .. }) = self.entries.get(i) {
                if other != uri {
                    i += 1;
                    continue;
                }
                let next = self.entries.remove(i).expect("it is there");
                self.bytes -= next.size();
                if let Entry::Change { text, .. } = next {
                    more.push(text);
                }
            }
        }
        Some((entry, more))
    }
}

/// The messages of the server, as far as we read them.
#[derive(Deserialize)]
struct Incoming<'a> {
    #[serde(default)]
    id: Option<Id>,
    #[serde(default)]
    method: Option<String>,
    #[serde(default, borrow)]
    params: Option<&'a RawValue>,
    #[serde(default, borrow)]
    result: Option<&'a RawValue>,
    #[serde(default)]
    error: Option<ResponseError>,
}

#[derive(Deserialize)]
struct ResponseError {
    code: i64,
    message: String,
}

#[derive(Serialize)]
struct Outgoing<'a, P> {
    jsonrpc: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    id: Option<i64>,
    method: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    params: Option<P>,
}

fn body<P: Serialize + Send + 'static>(
    id: Option<i64>,
    method: &'static str,
    params: Option<P>,
) -> Body {
    Box::new(move || {
        let message = Outgoing {
            jsonrpc: "2.0",
            id,
            method,
            params,
        };
        serde_json::to_vec(&message).expect("our messages are valid JSON")
    })
}

impl Connection {
    /// Starts the reader and the writer thread.
    pub(crate) fn new(
        reader: impl Read + Send + 'static,
        writer: impl Write + Send + 'static,
        handler: Arc<dyn Handler>,
    ) -> Self {
        let shared = Arc::new(Shared {
            queue: Mutex::new(Queue {
                entries: VecDeque::new(),
                bytes: 0,
                pending: HashMap::new(),
                next_id: 1,
                encoding: Encoding::Utf16,
                language: LanguageKind::Rust,
                closing: false,
                ended: false,
                writing_since: None,
                last_received: Instant::now(),
            }),
            wake: Condvar::new(),
            handler,
            versions: Versions::default(),
        });
        let for_reader = shared.clone();
        thread::Builder::new()
            .name("lsp reader".into())
            .spawn(move || read_loop(&for_reader, reader))
            .expect("a thread for the reader");
        let for_writer = shared.clone();
        thread::Builder::new()
            .name("lsp writer".into())
            .spawn(move || write_loop(&for_writer, writer))
            .expect("a thread for the writer");
        Self { shared }
    }

    pub(crate) fn versions(&self) -> Versions {
        self.shared.versions.clone()
    }

    /// The language of the documents, and how the server counts a column. Call it before the first document.
    pub(crate) fn set_language(&self, language: &str, encoding: Encoding) {
        let mut queue = self.shared.lock();
        queue.language = LanguageKind::from(language.to_owned());
        queue.encoding = encoding;
    }

    /// Queues a request. `done` gets the answer, or [`Unavailable::Stopped`] when the connection ends first.
    pub(crate) fn request<P: Serialize + Send + 'static>(
        &self,
        method: &'static str,
        params: Option<P>,
        done: impl FnOnce(Result<&RawValue, Unavailable>) + Send + 'static,
    ) -> i64 {
        let mut queue = self.shared.lock();
        let id = queue.next_id;
        queue.next_id += 1;
        if queue.ended {
            drop(queue);
            done(Err(Unavailable::Stopped));
            return id;
        }
        queue.pending.insert(
            id,
            Pending {
                done: Box::new(done),
                sent: None,
            },
        );
        queue.push(Entry::Message {
            id: Some(id),
            body: body(Some(id), method, params),
        });
        self.shared.wake.notify_one();
        id
    }

    /// A request whose future cancels it when dropped.
    pub(crate) fn ask<T: DeserializeOwned + Send + 'static>(
        &self,
        method: &'static str,
        params: impl Serialize + Send + 'static,
    ) -> Asking<T> {
        self.ask_with(method, params, Ok)
    }

    /// As [`Connection::ask`]. `convert` runs on the thread that reads, not on the thread that waits.
    pub(crate) fn ask_with<T: DeserializeOwned, U: Send + 'static>(
        &self,
        method: &'static str,
        params: impl Serialize + Send + 'static,
        convert: impl FnOnce(T) -> Result<U, Unavailable> + Send + 'static,
    ) -> Asking<U> {
        let (sender, receiver) = oneshot::channel();
        let id = self.request(method, Some(params), move |answer| {
            let answer = answer.and_then(|raw| {
                serde_json::from_str(raw.get()).map_err(|error| {
                    Unavailable::Failed(format!("a broken answer to {method}: {error}"))
                })
            });
            let _ = sender.send(answer.and_then(convert));
        });
        Asking {
            receiver,
            cancel: Some((Arc::downgrade(&self.shared), id)),
        }
    }

    /// Cancels a request of [`Connection::request`]. Its `done` does not run.
    pub(crate) fn cancel(&self, id: i64) {
        self.shared.cancel(id);
    }

    pub(crate) fn notify<P: Serialize + Send + 'static>(
        &self,
        method: &'static str,
        params: Option<P>,
    ) {
        self.push(Entry::Message {
            id: None,
            body: body(None, method, params),
        });
    }

    pub(crate) fn open(&self, uri: Arc<str>, snapshot: Snapshot) {
        self.push(Entry::Open { uri, snapshot });
    }

    pub(crate) fn change(&self, uri: Arc<str>, text: Text) {
        self.push(Entry::Change { uri, text });
    }

    pub(crate) fn close(&self, uri: Arc<str>) {
        self.push(Entry::Close { uri });
    }

    /// The writer writes what is queued, then closes its stream.
    pub(crate) fn finish(&self) {
        self.shared.lock().closing = true;
        self.shared.wake.notify_one();
    }

    /// Drops what is queued and ends all waiting requests with [`Unavailable::Stopped`].
    pub(crate) fn end(&self, reason: &str) {
        self.shared.end(reason);
    }

    /// Whether a message waits longer than `write` for the server to read it, or the oldest request has no answer
    /// for `answer` while the server sent nothing.
    pub(crate) fn hung(&self, now: Instant, write: Duration, answer: Duration) -> bool {
        let queue = self.shared.lock();
        let writing = queue
            .writing_since
            .is_some_and(|since| now.saturating_duration_since(since) > write);
        let oldest = queue
            .pending
            .values()
            .filter_map(|pending| pending.sent)
            .min();
        let silent = oldest.is_some_and(|sent| {
            now.saturating_duration_since(sent.max(queue.last_received)) > answer
        });
        writing || silent
    }

    fn push(&self, entry: Entry) {
        let mut queue = self.shared.lock();
        if !queue.ended {
            queue.push(entry);
            self.shared.wake.notify_one();
        }
    }
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Queue> {
        self.queue
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn end(&self, reason: &str) {
        let pending = {
            let mut queue = self.lock();
            if queue.ended {
                return;
            }
            queue.ended = true;
            queue.entries.clear();
            queue.bytes = 0;
            mem::take(&mut queue.pending)
        };
        self.wake.notify_all();
        for (_, pending) in pending {
            (pending.done)(Err(Unavailable::Stopped));
        }
        self.handler.ended(reason);
    }

    fn cancel(&self, id: i64) {
        let mut queue = self.lock();
        if queue.pending.remove(&id).is_none() {
            return;
        }
        let queued = (queue.entries.iter())
            .position(|entry| matches!(entry, Entry::Message { id: Some(i), .. } if *i == id));
        match queued {
            Some(i) => {
                let entry = queue.entries.remove(i).expect("it is there");
                queue.bytes -= entry.size();
            }
            None => {
                let params = CancelParams {
                    id: gen_lsp_types::Id::Int(id as i32),
                };
                queue.push(Entry::Message {
                    id: None,
                    body: body(None, "$/cancelRequest", Some(params)),
                });
                self.wake.notify_one();
            }
        }
    }

    fn dispatch(&self, message: &[u8]) -> Result<(), String> {
        let message: Incoming = serde_json::from_slice(message)
            .map_err(|error| format!("a broken message from the server: {error}"))?;
        match (message.id, message.method) {
            (Some(id), Some(method)) => {
                let answer = match self.handler.request(&method, message.params) {
                    Ok(result) => {
                        serde_json::json!({ "jsonrpc": "2.0", "id": id, "result": result })
                    }
                    Err((code, text)) => serde_json::json!({
                        "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": text },
                    }),
                };
                let bytes = serde_json::to_vec(&answer).expect("valid JSON");
                let mut queue = self.lock();
                if !queue.ended {
                    queue.push(Entry::Message {
                        id: None,
                        body: Box::new(move || bytes),
                    });
                    self.wake.notify_one();
                }
            }
            (None, Some(method)) => self.handler.notification(&method, message.params),
            (Some(Id::Number(id)), None) => {
                // A late answer to a cancelled request finds nothing here.
                let pending = self.lock().pending.remove(&id);
                if let Some(pending) = pending {
                    let null;
                    let answer = match message.error {
                        Some(error) => Err(unavailable(error)),
                        None => Ok(match message.result {
                            Some(result) => result,
                            None => {
                                null = RawValue::from_string("null".into()).expect("valid JSON");
                                &*null
                            }
                        }),
                    };
                    (pending.done)(answer);
                }
            }
            _ => {}
        }
        Ok(())
    }
}

fn unavailable(error: ResponseError) -> Unavailable {
    match error.code {
        // ContentModified, RequestCancelled
        -32801 | -32800 => Unavailable::Outdated,
        // MethodNotFound
        -32601 => Unavailable::NotSupported,
        _ => Unavailable::Failed(error.message),
    }
}

fn read_loop(shared: &Shared, reader: impl Read) {
    let mut end = EndOnDrop {
        shared,
        reason: "the reader of the client panicked".to_owned(),
    };
    let mut reader = BufReader::with_capacity(64 << 10, reader);
    end.reason = loop {
        match framing::read(&mut reader) {
            Ok(Some(message)) => {
                shared.lock().last_received = Instant::now();
                if let Err(reason) = shared.dispatch(&message) {
                    break reason;
                }
            }
            Ok(None) => break "the server closed its output".to_owned(),
            Err(error) => break format!("cannot read from the server: {error}"),
        }
    };
}

/// Ends the client when the reader stops, also by a panic in the code that handles an answer: else each waiting
/// question waits for ever.
struct EndOnDrop<'a> {
    shared: &'a Shared,
    reason: String,
}

impl Drop for EndOnDrop<'_> {
    fn drop(&mut self) {
        self.shared.end(&self.reason);
    }
}

/// The state of an open document on the writer thread.
struct Document {
    version: i32,
    cr: bool,
}

fn write_loop(shared: &Shared, mut writer: impl Write) {
    let mut documents: HashMap<Arc<str>, Document> = HashMap::new();
    loop {
        let (entry, more, encoding, language) = {
            let mut queue = shared.lock();
            loop {
                if queue.ended {
                    return;
                }
                if let Some((entry, more)) = queue.pop() {
                    queue.writing_since = Some(Instant::now());
                    break (entry, more, queue.encoding, queue.language.clone());
                }
                if queue.closing {
                    return;
                }
                queue = shared
                    .wake
                    .wait(queue)
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
            }
        };
        let mut id = None;
        let message = match entry {
            Entry::Message { id: request, body } => {
                id = request;
                Some(body())
            }
            Entry::Open { uri, snapshot } => {
                shared.versions.add(&uri, 1, snapshot.version());
                let text = snapshot.text(0..snapshot.len()).into_owned();
                documents.insert(
                    uri.clone(),
                    Document {
                        version: 1,
                        cr: text.contains('\r'),
                    },
                );
                let item = TextDocumentItem {
                    uri: (*uri).into(),
                    language_id: language,
                    version: 1,
                    text,
                };
                Some(body(
                    None,
                    "textDocument/didOpen",
                    Some(DidOpenTextDocumentParams {
                        text_document: item,
                    }),
                )())
            }
            Entry::Change { uri, text } => documents.get_mut(&uri).map(|document| {
                let mut texts = vec![text];
                texts.extend(more);
                let content_changes =
                    sync::changes(&texts, encoding, &mut document.cr, sync::MAX_HUNKS);
                document.version += 1;
                if let Some(last) = texts.last() {
                    shared
                        .versions
                        .add(&uri, document.version, last.after().version());
                }
                let text_document = VersionedTextDocumentIdentifier {
                    version: document.version,
                    text_document_identifier: TextDocumentIdentifier { uri: (*uri).into() },
                };
                let params = DidChangeTextDocumentParams {
                    text_document,
                    content_changes,
                };
                body(None, "textDocument/didChange", Some(params))()
            }),
            Entry::Close { uri } => documents.remove(&uri).map(|_| {
                shared.versions.forget(&uri);
                let params = DidCloseTextDocumentParams {
                    text_document: TextDocumentIdentifier { uri: (*uri).into() },
                };
                body(None, "textDocument/didClose", Some(params))()
            }),
        };
        let result = message.map_or(Ok(()), |message| framing::write(&mut writer, &message));
        {
            let mut queue = shared.lock();
            queue.writing_since = None;
            if let Some(pending) = id.and_then(|id| queue.pending.get_mut(&id)) {
                pending.sent = Some(Instant::now());
            }
        }
        if let Err(error) = result {
            shared.end(&format!("cannot write to the server: {error}"));
            return;
        }
    }
}

/// The answer to [`Connection::ask`]. A drop before the answer cancels the request.
pub(crate) struct Asking<T> {
    receiver: oneshot::Receiver<Result<T, Unavailable>>,
    cancel: Option<(Weak<Shared>, i64)>,
}

impl<T> Future for Asking<T> {
    type Output = Result<T, Unavailable>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let this = self.get_mut();
        let answer = match Pin::new(&mut this.receiver).poll(cx) {
            Poll::Pending => return Poll::Pending,
            Poll::Ready(answer) => answer,
        };
        this.cancel = None;
        Poll::Ready(answer.unwrap_or(Err(Unavailable::Stopped)))
    }
}

impl<T> Drop for Asking<T> {
    fn drop(&mut self) {
        if let Some((shared, id)) = self.cancel.take()
            && let Some(shared) = shared.upgrade()
        {
            shared.cancel(id);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{
        io::{PipeReader, PipeWriter, pipe},
        sync::mpsc,
    };

    use futures::executor::block_on;
    use serde_json::json;

    use super::*;

    struct Recorder {
        settings: Value,
        ended: mpsc::Sender<String>,
    }

    impl Handler for Recorder {
        fn request(&self, method: &str, params: Option<&RawValue>) -> Result<Value, (i64, String)> {
            crate::server::answer(&self.settings, method, params)
        }

        fn notification(&self, _: &str, _: Option<&RawValue>) {}

        fn ended(&self, reason: &str) {
            let _ = self.ended.send(reason.to_owned());
        }
    }

    /// The other end of the pipes.
    struct Fake {
        input: BufReader<PipeReader>,
        output: PipeWriter,
    }

    impl Fake {
        fn read_raw(&mut self) -> Vec<u8> {
            framing::read(&mut self.input).unwrap().expect("a message")
        }

        fn read(&mut self) -> Value {
            serde_json::from_slice(&self.read_raw()).unwrap()
        }

        fn send(&mut self, message: Value) {
            framing::write(&mut self.output, &serde_json::to_vec(&message).unwrap()).unwrap();
        }
    }

    fn connect() -> (Connection, Fake, mpsc::Receiver<String>) {
        let (client_input, output) = pipe().unwrap();
        let (input, client_output) = pipe().unwrap();
        let (ended, end) = mpsc::channel();
        let recorder = Recorder {
            settings: json!({ "checkOnSave": true }),
            ended,
        };
        let connection = Connection::new(client_input, client_output, Arc::new(recorder));
        (
            connection,
            Fake {
                input: BufReader::new(input),
                output,
            },
            end,
        )
    }

    /// Waits for a future at most 10 s, so that a deadlock fails the test and does not stop it.
    fn wait<T: Send + 'static>(future: impl Future<Output = T> + Send + 'static) -> T {
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || sender.send(block_on(future)));
        receiver
            .recv_timeout(Duration::from_secs(10))
            .expect("an answer, not a deadlock")
    }

    #[test]
    fn a_dropped_question_is_cancelled_and_its_late_answer_is_dropped() {
        let (connection, mut fake, _end) = connect();
        let slow = connection.ask::<Value>("test/slow", json!({}));
        let request = fake.read();
        drop(slow);
        let cancel = fake.read();
        assert_eq!(cancel["method"], "$/cancelRequest");
        assert_eq!(cancel["params"]["id"], request["id"]);

        fake.send(json!({ "jsonrpc": "2.0", "id": request["id"], "result": "late" }));
        let fast = connection.ask::<String>("test/fast", json!({}));
        let request = fake.read();
        fake.send(json!({ "jsonrpc": "2.0", "id": request["id"], "result": "fast" }));
        assert_eq!(wait(fast), Ok("fast".to_owned()));
    }

    #[test]
    fn a_server_that_writes_much_and_reads_nothing_does_not_stop_the_client() {
        let (connection, mut fake, _end) = connect();
        let big = "x".repeat(20 << 20);
        connection.notify("test/big", Some(json!({ "text": big.clone() })));
        let answer = connection.ask::<String>("test/after", json!({}));
        thread::spawn(move || {
            // It writes 20 MB before it reads, while the client writes 20 MB to it.
            fake.send(json!({ "jsonrpc": "2.0", "method": "test/big", "params": { "text": big } }));
            fake.read_raw();
            let request = fake.read();
            fake.send(json!({ "jsonrpc": "2.0", "id": request["id"], "result": "done" }));
            fake
        });
        assert_eq!(wait(answer), Ok("done".to_owned()));
    }

    #[test]
    fn each_request_of_the_server_gets_an_answer() {
        let (_connection, mut fake, _end) = connect();
        let configuration = json!({ "items": [{ "section": "rust-analyzer" }] });
        fake.send(json!({ "jsonrpc": "2.0", "id": 7, "method": "workspace/configuration", "params": configuration }));
        let create = json!({ "token": "rustAnalyzer/Indexing" });
        fake.send(json!({ "jsonrpc": "2.0", "id": "s", "method": "window/workDoneProgress/create", "params": create }));
        // rust-analyzer sends it without `params`.
        fake.send(json!({ "jsonrpc": "2.0", "id": 8, "method": "workspace/diagnostic/refresh" }));
        fake.send(json!({ "jsonrpc": "2.0", "id": 9, "method": "test/unknown" }));

        let settings = json!({ "checkOnSave": true });
        assert_eq!(
            fake.read(),
            json!({ "jsonrpc": "2.0", "id": 7, "result": [settings] })
        );
        assert_eq!(
            fake.read(),
            json!({ "jsonrpc": "2.0", "id": "s", "result": null })
        );
        assert_eq!(
            fake.read(),
            json!({ "jsonrpc": "2.0", "id": 8, "result": null })
        );
        let unknown = fake.read();
        assert_eq!(
            (&unknown["id"], &unknown["error"]["code"]),
            (&json!(9), &json!(-32601))
        );
    }

    #[test]
    fn a_waiting_question_ends_when_the_output_ends() {
        let (connection, mut fake, end) = connect();
        let answer = connection.ask::<Value>("test/never", json!({}));
        fake.read();
        drop(fake);
        assert_eq!(wait(answer), Err(Unavailable::Stopped));
        assert!(
            end.recv_timeout(Duration::from_secs(10)).is_ok(),
            "the owner hears about the end"
        );
    }
}
