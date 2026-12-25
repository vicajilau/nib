//! Sharing the clipboard between the computer and the device, in both directions.
//!
//! It is off unless the user turns it on, and then only while the stream lasts. What is shared
//! is a short list of kinds of content, each up to a limit: plain text, formatted text (HTML)
//! and PNG images. Anything else on the clipboard is left where it is. The computer's side goes
//! through the portal's clipboard, which works whichever window has the focus and is asked for
//! together with the screen-sharing session, so the system's own dialog says so. The device's
//! side talks to a local port the link carries, like the microphone does.
//!
//! On that port each message is one copy: a 4-byte big-endian length of the rest, a count of
//! items, and for each item the length of its type and the type, then the 4-byte length of its
//! data and the data. The computer greets a connection that passed the token check with a
//! single byte, [`SYNCING`], and the app only starts watching its clipboard once it has seen it.

use crate::daemon::auth::{verify_then, Token};
use crate::daemon::sync::lock;
use crate::daemon::DaemonError;
use ashpd::desktop::clipboard::{Clipboard, RequestClipboardOptions, SetSelectionOptions};
use ashpd::desktop::remote_desktop::RemoteDesktop;
use ashpd::desktop::Session;
use futures_util::StreamExt;
use std::io::{ErrorKind, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::os::fd::OwnedFd;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, LazyLock, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

/// The most that is shared in one copy, all its items together. A clipboard holding more than
/// this is not something somebody is moving to a phone, and a link shouldn't be tied up by it.
pub const MAX_CLIP: usize = 16 * 1024 * 1024;

/// Most items in one copy: the same content in a few forms.
const MAX_ITEMS: usize = 4;

/// What the app is told when the computer is sharing the clipboard with it.
pub const SYNCING: u8 = 1;

pub const TEXT: &str = "text/plain;charset=utf-8";
pub const HTML: &str = "text/html";
pub const PNG: &str = "image/png";

/// The kinds of content that are shared.
const ALLOWED: [&str; 3] = [TEXT, HTML, PNG];

/// What a portal offers text as, in order of preference.
/// Offered along with a copy that came from a device, which no content has: it tells the other
/// bridges that the copy is already being passed on, so they don't read it back from the portal.
const RELAYED: &str = "application/x-nib-clipboard";

const TEXT_TYPES: [&str; 2] = ["text/plain;charset=utf-8", "text/plain"];

/// One kind of content of a copy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub mime: String,
    pub data: Vec<u8>,
}

/// What one copy holds.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Clip {
    pub items: Vec<Item>,
}

impl Clip {
    fn size(&self) -> usize {
        self.items.iter().map(|i| i.data.len()).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// The data of the item of this kind, if the copy has one. The portal's plain `text/plain`
    /// is the text.
    fn data_of(&self, mime: &str) -> Option<&[u8]> {
        let mime = if mime == "text/plain" { TEXT } else { mime };
        self.items
            .iter()
            .find(|i| i.mime == mime)
            .map(|i| i.data.as_slice())
    }

    /// The kinds the portal is offered, which for text includes the plain form too.
    fn portal_types(&self) -> Vec<&str> {
        let mut types: Vec<&str> = self.items.iter().map(|i| i.mime.as_str()).collect();
        if types.contains(&TEXT) {
            types.push("text/plain");
        }
        types.push(RELAYED);
        types
    }
}

/// Whether `data` is what its kind says it is. Text and HTML must be UTF-8 and a PNG must start
/// like one: what comes from the device is not trusted to be anything in particular.
fn is_valid(mime: &str, data: &[u8]) -> bool {
    match mime {
        TEXT | HTML => std::str::from_utf8(data).is_ok(),
        PNG => data.starts_with(b"\x89PNG\r\n\x1a\n"),
        _ => false,
    }
}

/// Writes one copy.
pub fn write_clip(out: &mut impl Write, clip: &Clip) -> std::io::Result<()> {
    if clip.is_empty() || clip.items.len() > MAX_ITEMS || clip.size() > MAX_CLIP {
        return Err(ErrorKind::InvalidInput.into());
    }
    let mut body = vec![clip.items.len() as u8];
    for item in &clip.items {
        if !ALLOWED.contains(&item.mime.as_str()) {
            return Err(ErrorKind::InvalidInput.into());
        }
        body.push(item.mime.len() as u8);
        body.extend_from_slice(item.mime.as_bytes());
        body.extend_from_slice(&(item.data.len() as u32).to_be_bytes());
        body.extend_from_slice(&item.data);
    }
    let mut message = Vec::with_capacity(4 + body.len());
    message.extend_from_slice(&(body.len() as u32).to_be_bytes());
    message.extend_from_slice(&body);
    out.write_all(&message)
}

/// Reads one copy. A message that is too large, that holds a kind that isn't shared or data that
/// isn't what its kind says, ends the connection: the other side isn't speaking this protocol.
pub fn read_clip(input: &mut impl Read) -> std::io::Result<Clip> {
    let bad = || std::io::Error::from(ErrorKind::InvalidData);
    let mut length = [0u8; 4];
    input.read_exact(&mut length)?;
    let length = u32::from_be_bytes(length) as usize;
    if length > MAX_CLIP + 1024 {
        return Err(bad());
    }
    let mut body = vec![0u8; length];
    input.read_exact(&mut body)?;
    let mut rest = body.as_slice();
    let mut take = |n: usize| -> std::io::Result<&[u8]> {
        if rest.len() < n {
            return Err(bad());
        }
        let (head, tail) = rest.split_at(n);
        rest = tail;
        Ok(head)
    };
    let count = take(1)?[0] as usize;
    if count == 0 || count > MAX_ITEMS {
        return Err(bad());
    }
    let mut clip = Clip::default();
    for _ in 0..count {
        let mime_length = take(1)?[0] as usize;
        let mime = std::str::from_utf8(take(mime_length)?)
            .map_err(|_| bad())?
            .to_string();
        let data_length = u32::from_be_bytes(take(4)?.try_into().map_err(|_| bad())?) as usize;
        let data = take(data_length)?.to_vec();
        if !ALLOWED.contains(&mime.as_str())
            || !is_valid(&mime, &data)
            || clip.items.iter().any(|i| i.mime == mime)
        {
            return Err(bad());
        }
        clip.items.push(Item { mime, data });
    }
    if clip.size() > MAX_CLIP {
        return Err(bad());
    }
    Ok(clip)
}

#[derive(Default)]
struct Shared {
    /// The app's connection.
    client: Mutex<Option<TcpStream>>,
}

/// Sends copies to the app, from wherever the computer's clipboard is watched.
#[derive(Clone)]
pub struct Outgoing(Arc<Shared>);

impl Outgoing {
    /// Sends `clip` to the app if it is connected. Whether it was is the answer; a failed
    /// write drops the connection, which the app opens again by itself.
    pub fn send(&self, clip: &Clip) -> bool {
        let mut client = lock(&self.0.client);
        let Some(stream) = client.as_mut() else {
            return false;
        };
        if write_clip(stream, clip).is_ok() {
            return true;
        }
        if let Some(stream) = client.take() {
            let _ = stream.shutdown(Shutdown::Both);
        }
        false
    }
}

/// Serves the clipboard on a local port for as long as the stream lasts.
pub struct ClipboardServer {
    port: u16,
    shared: Arc<Shared>,
    stop: Arc<AtomicBool>,
    accept: Option<JoinHandle<()>>,
}

impl ClipboardServer {
    /// Opens a free local port. Only a connection that starts with `token` is served. What the
    /// app copies comes out of the receiver.
    pub fn bind(token: Token) -> std::io::Result<(Self, Receiver<Clip>)> {
        let listener = TcpListener::bind(("127.0.0.1", 0))?;
        listener.set_nonblocking(true)?;
        let port = listener.local_addr()?.port();
        let shared = Arc::new(Shared::default());
        let stop = Arc::new(AtomicBool::new(false));
        let (incoming, received) = mpsc::channel();

        let (accept_shared, accept_stop) = (shared.clone(), stop.clone());
        let accept = thread::spawn(move || {
            while !accept_stop.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let shared = accept_shared.clone();
                        let incoming = incoming.clone();
                        verify_then(&token, stream, move |stream| {
                            listen_to(&shared, stream, incoming)
                        });
                    }
                    Err(e) if e.kind() == ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(20));
                    }
                    Err(e) => {
                        tracing::warn!("Clipboard listener error: {e}");
                        thread::sleep(Duration::from_millis(100));
                    }
                }
            }
        });
        Ok((
            Self {
                port,
                shared,
                stop,
                accept: Some(accept),
            },
            received,
        ))
    }

    /// The local port the clipboard is served on.
    pub fn port(&self) -> u16 {
        self.port
    }

    /// A way to send copies to the app.
    pub fn outgoing(&self) -> Outgoing {
        Outgoing(self.shared.clone())
    }

    /// Closes the connection and gives the port back.
    pub fn shutdown(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(stream) = lock(&self.shared.client).take() {
            let _ = stream.shutdown(Shutdown::Both);
        }
        if let Some(accept) = self.accept.take() {
            let _ = accept.join();
        }
    }
}

impl Drop for ClipboardServer {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Greets the app and passes on what it copies until it goes. A newer connection takes over
/// from an older one.
fn listen_to(shared: &Arc<Shared>, mut stream: TcpStream, incoming: Sender<Clip>) {
    let _ = stream.set_nodelay(true);
    let Ok(mut reader) = stream.try_clone() else {
        return;
    };
    if stream.write_all(&[SYNCING]).is_err() {
        return;
    }
    if let Some(previous) = lock(&shared.client).replace(stream) {
        let _ = previous.shutdown(Shutdown::Both);
    }
    let shared = shared.clone();
    thread::spawn(move || {
        while let Ok(clip) = read_clip(&mut reader) {
            if incoming.send(clip).is_err() {
                break;
            }
        }
        // Only forget the connection if it is still this one's.
        let mut client = lock(&shared.client);
        let ours = client
            .as_ref()
            .is_some_and(|c| c.peer_addr().ok() == reader.peer_addr().ok());
        if ours {
            *client = None;
        }
    });
}

/// Asks the portal for the clipboard of a screen-sharing session that hasn't started yet. The
/// system's dialog then names it among what is shared.
pub async fn request_for(session: &Session<RemoteDesktop>) -> Result<(), DaemonError> {
    let clipboard = Clipboard::new().await?;
    clipboard
        .request(session, RequestClipboardOptions::default())
        .await?;
    Ok(())
}

/// The portal's name for each shared kind that its offer includes.
fn wanted(offered: &[String]) -> Vec<&'static str> {
    let has = |mime: &str| offered.iter().any(|o| o == mime);
    let mut wanted = Vec::new();
    if let Some(text) = TEXT_TYPES.into_iter().find(|t| has(t)) {
        wanted.push(text);
    }
    wanted.extend([HTML, PNG].into_iter().filter(|m| has(m)));
    wanted
}

/// Told when what the device copied is pasted on the computer, so the person sees where it came
/// from.
pub type PasteNotice = Arc<dyn Fn() + Send + Sync>;

/// How soon after a notice another one is held back: a program that is pasted into asks for the
/// content more than once.
const NOTICE_EVERY: Duration = Duration::from_secs(2);

/// The devices that share the clipboard right now, so that what one of them copies reaches
/// the others too: the last copy anywhere is the clipboard everywhere.
struct Peer {
    id: u64,
    outgoing: Outgoing,
    /// What that bridge moved last, which is told about what it is sent here too.
    last: Arc<Mutex<Option<Clip>>>,
}

static PEERS: LazyLock<Mutex<Vec<Peer>>> = LazyLock::new(Mutex::default);
static NEXT_PEER: AtomicU64 = AtomicU64::new(1);

fn join(outgoing: Outgoing, last: Arc<Mutex<Option<Clip>>>) -> u64 {
    let id = NEXT_PEER.fetch_add(1, Ordering::SeqCst);
    lock(&PEERS).push(Peer { id, outgoing, last });
    id
}

fn leave(id: u64) {
    lock(&PEERS).retain(|p| p.id != id);
}

/// Sends a copy that came from the device `from` to every other device.
fn forward(from: u64, clip: &Clip) {
    for peer in lock(&PEERS).iter().filter(|p| p.id != from) {
        *lock(&peer.last) = Some(clip.clone());
        peer.outgoing.send(clip);
    }
}

/// Keeps the computer's clipboard and the app's in step for as long as it lives.
pub struct Bridge {
    id: u64,
    tasks: Vec<tokio::task::JoinHandle<()>>,
}

impl Bridge {
    /// Starts sharing. What is copied on the computer goes to the app, and what is copied on the
    /// device becomes what the computer pastes, announced by `notice` when it is pasted.
    pub async fn start(
        session: Arc<Session<RemoteDesktop>>,
        outgoing: Outgoing,
        received: Receiver<Clip>,
        notice: PasteNotice,
    ) -> Result<Self, DaemonError> {
        // Making sure the portal has a clipboard before anything is spawned.
        Clipboard::new().await?;
        tracing::info!("Sharing the clipboard with the device");
        // What was last moved either way, so what one side just received is not sent back.
        let last: Arc<Mutex<Option<Clip>>> = Arc::default();
        // What the computer is offering to paste, until somebody takes it.
        let offered: Arc<Mutex<Option<Clip>>> = Arc::default();
        let ours = format!("{:?}", session);
        let mut tasks = Vec::new();
        let id = join(outgoing.clone(), last.clone());

        {
            let (session, last, ours) = (session.clone(), last.clone(), ours.clone());
            tasks.push(tokio::spawn(async move {
                let Ok(clipboard) = Clipboard::new().await else {
                    return;
                };
                let Ok(changes) = clipboard
                    .receive_selection_owner_changed::<RemoteDesktop>()
                    .await
                else {
                    tracing::warn!("Can't watch the computer's clipboard");
                    return;
                };
                tracing::info!("Watching the computer's clipboard in {:?}", session);
                let mut changes = Box::pin(changes);
                while let Some((changed_in, change)) = changes.next().await {
                    tracing::info!(
                        "The computer's clipboard changed in {changed_in:?}, owner: {:?}, kinds: {:?}",
                        change.session_is_owner(),
                        change.mime_types()
                    );
                    // A copy that came from a device is passed on to the others directly.
                    if format!("{changed_in:?}") != ours
                        || change.session_is_owner() == Some(true)
                        || change.mime_types().iter().any(|m| m == RELAYED)
                    {
                        continue;
                    }
                    let clip =
                        read_selection(&clipboard, &session, &wanted(change.mime_types())).await;
                    if clip.is_empty() || lock(&last).replace(clip.clone()).as_ref() == Some(&clip)
                    {
                        continue;
                    }
                    let sent = outgoing.send(&clip);
                    tracing::info!(
                        "Clipboard of the computer ({} bytes, {} kinds): {}",
                        clip.size(),
                        clip.items.len(),
                        if sent {
                            "sent to the device"
                        } else {
                            "the device isn't connected to the clipboard"
                        }
                    );
                }
            }));
        }

        // What the app copies arrives on a thread; this hands it to async code.
        let (to_computer, mut from_app) = tokio::sync::mpsc::unbounded_channel::<Clip>();
        thread::spawn(move || {
            while let Ok(clip) = received.recv() {
                if to_computer.send(clip).is_err() {
                    break;
                }
            }
        });
        {
            let (session, last, offered) = (session.clone(), last.clone(), offered.clone());
            tasks.push(tokio::spawn(async move {
                let Ok(clipboard) = Clipboard::new().await else {
                    return;
                };
                while let Some(clip) = from_app.recv().await {
                    if lock(&last).replace(clip.clone()).as_ref() == Some(&clip) {
                        continue;
                    }
                    forward(id, &clip);
                    tracing::info!(
                        "Clipboard of the device ({} bytes, {} kinds) offered to the computer",
                        clip.size(),
                        clip.items.len()
                    );
                    let types: Vec<String> = clip
                        .portal_types()
                        .into_iter()
                        .map(str::to_string)
                        .collect();
                    *lock(&offered) = Some(clip);
                    let types: Vec<&str> = types.iter().map(String::as_str).collect();
                    let options = SetSelectionOptions::default().set_mime_types(&types);
                    if let Err(e) = clipboard.set_selection(&session, options).await {
                        tracing::info!("Couldn't set the computer's clipboard: {e}");
                    }
                }
            }));
        }

        tasks.push(tokio::spawn(async move {
            let Ok(clipboard) = Clipboard::new().await else {
                return;
            };
            let Ok(transfers) = clipboard
                .receive_selection_transfer::<RemoteDesktop>()
                .await
            else {
                tracing::warn!("Can't tell when the computer pastes");
                return;
            };
            let mut transfers = Box::pin(transfers);
            let mut last_notice: Option<std::time::Instant> = None;
            while let Some((asked_in, mime, serial)) = transfers.next().await {
                if format!("{asked_in:?}") != ours {
                    continue;
                }
                let data = lock(&offered)
                    .as_ref()
                    .and_then(|clip| clip.data_of(&mime).map(<[u8]>::to_vec));
                if data.is_some() && last_notice.is_none_or(|at| at.elapsed() >= NOTICE_EVERY) {
                    last_notice = Some(std::time::Instant::now());
                    notice();
                }
                let delivered = match data {
                    Some(data) => deliver(&clipboard, &asked_in, serial, data).await,
                    None => false,
                };
                if let Err(e) = clipboard
                    .selection_write_done(&asked_in, serial, delivered)
                    .await
                {
                    tracing::info!("Couldn't finish the clipboard transfer: {e}");
                }
            }
        }));
        Ok(Self { id, tasks })
    }

    pub fn stop(&mut self) {
        leave(self.id);
        for task in self.tasks.drain(..) {
            task.abort();
        }
    }
}

impl Drop for Bridge {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Reads what the portal offers of the `wanted` kinds, as much as fits in [`MAX_CLIP`]. A kind
/// that is too large or isn't what it says is left out.
async fn read_selection(
    clipboard: &Clipboard,
    session: &Session<RemoteDesktop>,
    wanted: &[&str],
) -> Clip {
    let mut clip = Clip::default();
    for mime in wanted {
        let kind = if *mime == "text/plain" { TEXT } else { mime };
        let room = MAX_CLIP - clip.size();
        let fd = match clipboard.selection_read(session, mime).await {
            Ok(fd) => fd,
            Err(e) => {
                tracing::info!("The portal wouldn't give the clipboard as {mime}: {e}");
                continue;
            }
        };
        let data = tokio::task::spawn_blocking(move || read_limited(fd.into(), room)).await;
        match data {
            Ok(Ok(Some(data))) if is_valid(kind, &data) => {
                if !clip.items.iter().any(|i| i.mime == kind) {
                    clip.items.push(Item {
                        mime: kind.to_string(),
                        data,
                    });
                }
            }
            Ok(Ok(Some(data))) => {
                tracing::info!("The clipboard as {mime} isn't valid ({} bytes)", data.len());
            }
            Ok(Ok(None)) => tracing::info!("The clipboard as {mime} is too large"),
            Ok(Err(e)) => tracing::info!("Couldn't read the clipboard as {mime}: {e}"),
            Err(e) => tracing::info!("Couldn't read the clipboard as {mime}: {e}"),
        }
    }
    clip
}

/// Reads all of `fd` if it is at most `limit` bytes.
fn read_limited(fd: OwnedFd, limit: usize) -> std::io::Result<Option<Vec<u8>>> {
    let mut bytes = Vec::new();
    std::fs::File::from(fd)
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)?;
    Ok((bytes.len() <= limit).then_some(bytes))
}

/// Writes `data` to whoever is pasting. Whether it all went is the answer.
async fn deliver(
    clipboard: &Clipboard,
    session: &Session<RemoteDesktop>,
    serial: u32,
    data: Vec<u8>,
) -> bool {
    let Ok(fd) = clipboard.selection_write(session, serial).await else {
        return false;
    };
    tokio::task::spawn_blocking(move || {
        std::fs::File::from(OwnedFd::from(fd))
            .write_all(&data)
            .is_ok()
    })
    .await
    .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::daemon::auth::TOKEN_LEN;

    const PNG_BYTES: &[u8] = b"\x89PNG\r\n\x1a\nrest of the image";

    fn text(s: &str) -> Item {
        Item {
            mime: TEXT.into(),
            data: s.as_bytes().to_vec(),
        }
    }

    fn clip(items: Vec<Item>) -> Clip {
        Clip { items }
    }

    #[test]
    fn a_copy_comes_out_as_it_went_in() {
        let copy = clip(vec![
            text("hello, wörld"),
            Item {
                mime: HTML.into(),
                data: b"<b>hello</b>".to_vec(),
            },
            Item {
                mime: PNG.into(),
                data: PNG_BYTES.to_vec(),
            },
        ]);
        let mut wire = Vec::new();
        write_clip(&mut wire, &copy).unwrap();
        assert_eq!(read_clip(&mut wire.as_slice()).unwrap(), copy);
        let mut empty_text = Vec::new();
        write_clip(&mut empty_text, &clip(vec![text("")])).unwrap();
        assert_eq!(
            read_clip(&mut empty_text.as_slice()).unwrap().items.len(),
            1
        );
    }

    #[test]
    fn nothing_over_the_limit_is_sent_or_accepted() {
        let big = Item {
            mime: TEXT.into(),
            data: vec![b'x'; MAX_CLIP + 1],
        };
        assert!(write_clip(&mut Vec::new(), &clip(vec![big])).is_err());
        let at_the_limit = Item {
            mime: TEXT.into(),
            data: vec![b'x'; MAX_CLIP],
        };
        let mut ok = Vec::new();
        write_clip(&mut ok, &clip(vec![at_the_limit])).unwrap();
        assert_eq!(read_clip(&mut ok.as_slice()).unwrap().size(), MAX_CLIP);
        let huge = ((MAX_CLIP + 4096) as u32).to_be_bytes();
        assert!(read_clip(&mut huge.as_slice()).is_err());
    }

    #[test]
    fn what_is_not_what_it_says_ends_the_conversation() {
        for (mime, data) in [
            (TEXT, vec![0xffu8, 0xfe]),
            (HTML, vec![0xff]),
            (PNG, b"GIF89a".to_vec()),
        ] {
            let mut wire = Vec::new();
            // Built by hand: `write_clip` would not check the data.
            let mut body = vec![1u8, mime.len() as u8];
            body.extend(mime.as_bytes());
            body.extend((data.len() as u32).to_be_bytes());
            body.extend(&data);
            wire.extend((body.len() as u32).to_be_bytes());
            wire.extend(body);
            assert!(read_clip(&mut wire.as_slice()).is_err(), "{mime}");
        }
        assert!(read_clip(&mut [0u8, 0, 0].as_slice()).is_err());
    }

    #[test]
    fn a_kind_that_is_not_shared_is_refused_both_ways() {
        let odd = Item {
            mime: "application/x-evil".into(),
            data: b"x".to_vec(),
        };
        assert!(write_clip(&mut Vec::new(), &clip(vec![odd])).is_err());
        let mime = b"application/x-evil";
        let mut body = vec![1u8, mime.len() as u8];
        body.extend(mime);
        body.extend(1u32.to_be_bytes());
        body.push(b'x');
        let mut wire = (body.len() as u32).to_be_bytes().to_vec();
        wire.extend(body);
        assert!(read_clip(&mut wire.as_slice()).is_err());
    }

    #[test]
    fn a_kind_twice_or_too_many_items_are_refused() {
        let twice = clip(vec![text("a"), text("b")]);
        let mut wire = Vec::new();
        write_clip(&mut wire, &twice).unwrap();
        assert!(read_clip(&mut wire.as_slice()).is_err());
        assert!(write_clip(&mut Vec::new(), &Clip::default()).is_err());
    }

    #[test]
    fn the_portal_offer_is_read_as_the_best_of_each_shared_kind() {
        let offer = |kinds: &[&str]| kinds.iter().map(|k| k.to_string()).collect::<Vec<_>>();
        assert_eq!(
            wanted(&offer(&[
                "text/plain",
                "text/plain;charset=utf-8",
                "image/png"
            ])),
            vec!["text/plain;charset=utf-8", "image/png"]
        );
        assert_eq!(wanted(&offer(&["text/plain"])), vec!["text/plain"]);
        assert!(wanted(&offer(&["image/jpeg", "text/uri-list"])).is_empty());
    }

    #[test]
    fn plain_text_is_offered_and_asked_for_under_both_names() {
        let copy = clip(vec![text("hi")]);
        assert_eq!(copy.portal_types(), vec![TEXT, "text/plain", RELAYED]);
        assert_eq!(copy.data_of("text/plain"), Some(b"hi".as_slice()));
        assert_eq!(copy.data_of(TEXT), Some(b"hi".as_slice()));
        assert_eq!(copy.data_of(PNG), None);
    }

    fn connect(port: u16, token: &Token) -> TcpStream {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        token.present(&mut stream).unwrap();
        stream
    }

    #[test]
    fn copies_go_both_ways_for_a_client_with_the_token() {
        let token = Token::from_bytes([7; TOKEN_LEN]);
        let (server, received) = ClipboardServer::bind(token.clone()).unwrap();
        let outgoing = server.outgoing();
        assert!(!outgoing.send(&clip(vec![text("nobody is listening")])));

        let mut app = connect(server.port(), &token);
        let mut greeting = [0u8; 1];
        app.read_exact(&mut greeting).unwrap();
        assert_eq!(greeting[0], SYNCING);

        let from_device = clip(vec![
            text("from the device"),
            Item {
                mime: PNG.into(),
                data: PNG_BYTES.to_vec(),
            },
        ]);
        write_clip(&mut app, &from_device).unwrap();
        assert_eq!(
            received.recv_timeout(Duration::from_secs(5)).unwrap(),
            from_device
        );

        let from_computer = clip(vec![text("from the computer")]);
        assert!(outgoing.send(&from_computer));
        assert_eq!(read_clip(&mut app).unwrap(), from_computer);
    }

    #[test]
    fn what_one_device_copies_reaches_the_others_and_not_itself() {
        let token = Token::from_bytes([9; TOKEN_LEN]);
        let mut apps = Vec::new();
        let mut ids = Vec::new();
        let mut lasts = Vec::new();
        let mut servers = Vec::new();
        for _ in 0..3 {
            let (server, _received) = ClipboardServer::bind(token.clone()).unwrap();
            let mut app = connect(server.port(), &token);
            let mut greeting = [0u8; 1];
            app.read_exact(&mut greeting).unwrap();
            let last = Arc::new(Mutex::new(None));
            ids.push(join(server.outgoing(), last.clone()));
            lasts.push(last);
            apps.push(app);
            servers.push(server);
        }
        let copy = clip(vec![text("last copy wins")]);
        forward(ids[0], &copy);
        assert_eq!(read_clip(&mut apps[1]).unwrap(), copy);
        assert_eq!(read_clip(&mut apps[2]).unwrap(), copy);
        assert_eq!(*lock(&lasts[1]), Some(copy.clone()));
        assert_eq!(*lock(&lasts[0]), None);
        apps[0]
            .set_read_timeout(Some(Duration::from_millis(200)))
            .unwrap();
        assert!(read_clip(&mut apps[0]).is_err());
        for id in ids {
            leave(id);
        }
    }

    #[test]
    fn a_client_without_the_token_is_not_served() {
        let token = Token::from_bytes([7; TOKEN_LEN]);
        let (server, received) = ClipboardServer::bind(token).unwrap();
        let wrong = Token::from_bytes([8; TOKEN_LEN]);
        let mut app = connect(server.port(), &wrong);
        let mut greeting = [0u8; 1];
        assert!(app.read_exact(&mut greeting).is_err());
        assert!(received.recv_timeout(Duration::from_millis(200)).is_err());
        assert!(!server.outgoing().send(&clip(vec![text("x")])));
    }
}
