//! The computer's side: the portal's clipboard, which tells when something is copied and asks for
//! it, and hands out what the device copied when it is pasted. It also passes what one device
//! copies on to the others, so the last copy anywhere is the clipboard everywhere.

use super::protocol::{is_valid, Clip, Item, HTML, MAX_CLIP, PNG, RELAYED, TEXT};
use super::server::Outgoing;
use crate::daemon::sync::lock;
use crate::daemon::DaemonError;
use ashpd::desktop::clipboard::{Clipboard, RequestClipboardOptions, SetSelectionOptions};
use ashpd::desktop::remote_desktop::RemoteDesktop;
use ashpd::desktop::Session;
use futures_util::StreamExt;
use std::io::{ErrorKind, Read, Write};
use std::os::fd::{AsRawFd, OwnedFd};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, LazyLock, Mutex};
use std::thread;
use std::time::{Duration, Instant};

/// What a portal offers text as, in order of preference.
const TEXT_TYPES: [&str; 2] = ["text/plain;charset=utf-8", "text/plain"];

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
        let id = join(outgoing.clone(), last.clone());

        let tasks = vec![
            tokio::spawn(watch_computer(
                session.clone(),
                ours.clone(),
                last.clone(),
                outgoing,
            )),
            tokio::spawn(offer_device_copies(
                session,
                id,
                last,
                offered.clone(),
                on_a_thread(received),
            )),
            tokio::spawn(serve_pastes(ours, offered, notice)),
        ];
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

/// What the app copies arrives on a thread; this hands it to async code.
fn on_a_thread(received: Receiver<Clip>) -> tokio::sync::mpsc::UnboundedReceiver<Clip> {
    let (to_computer, from_app) = tokio::sync::mpsc::unbounded_channel();
    thread::spawn(move || {
        while let Ok(clip) = received.recv() {
            if to_computer.send(clip).is_err() {
                break;
            }
        }
    });
    from_app
}

/// Sends what is copied on the computer to the device. Copies that came from a device are not
/// read: they are passed on to the other devices directly.
async fn watch_computer(
    session: Arc<Session<RemoteDesktop>>,
    ours: String,
    last: Arc<Mutex<Option<Clip>>>,
    outgoing: Outgoing,
) {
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
        if format!("{changed_in:?}") != ours
            || change.session_is_owner() == Some(true)
            || change.mime_types().iter().any(|m| m == RELAYED)
        {
            continue;
        }
        let clip = read_selection(&clipboard, &session, &wanted(change.mime_types())).await;
        if clip.is_empty() || lock(&last).replace(clip.clone()).as_ref() == Some(&clip) {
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
}

/// Makes what the device copies the computer's clipboard, and passes it on to the other devices.
async fn offer_device_copies(
    session: Arc<Session<RemoteDesktop>>,
    id: u64,
    last: Arc<Mutex<Option<Clip>>>,
    offered: Arc<Mutex<Option<Clip>>>,
    mut from_app: tokio::sync::mpsc::UnboundedReceiver<Clip>,
) {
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
}

/// Hands out what the device copied when something on the computer pastes it, and says where it
/// came from.
async fn serve_pastes(ours: String, offered: Arc<Mutex<Option<Clip>>>, notice: PasteNotice) {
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

/// How long the program that owns the clipboard has to start and finish writing it.
const SOURCE_PATIENCE: Duration = Duration::from_secs(5);

/// Reads all of `fd` if it is at most `limit` bytes.
///
/// The portal hands out a pipe that does not block, and the program that owns the clipboard (a
/// browser, say, with an image) may not have written anything yet when it is first read: that is
/// an empty pipe, not the end of the data. So an empty pipe is waited on, up to
/// [`SOURCE_PATIENCE`] in all.
fn read_limited(fd: OwnedFd, limit: usize) -> std::io::Result<Option<Vec<u8>>> {
    let deadline = Instant::now() + SOURCE_PATIENCE;
    let mut file = std::fs::File::from(fd);
    let mut bytes = Vec::new();
    let mut chunk = [0u8; 64 * 1024];
    loop {
        match file.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                bytes.extend_from_slice(&chunk[..n]);
                if bytes.len() > limit {
                    return Ok(None);
                }
            }
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(e) if e.kind() == ErrorKind::WouldBlock => {
                let left = deadline.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    return Err(ErrorKind::TimedOut.into());
                }
                wait_until_readable(&file, left);
            }
            Err(e) => return Err(e),
        }
    }
    Ok(Some(bytes))
}

/// Blocks until `file` has something to read or has been closed, or `at_most` has passed.
fn wait_until_readable(file: &std::fs::File, at_most: Duration) {
    let mut watched = libc::pollfd {
        fd: file.as_raw_fd(),
        events: libc::POLLIN,
        revents: 0,
    };
    let millis = at_most.as_millis().min(i32::MAX as u128) as libc::c_int;
    // Whatever poll says, the next read tells what happened; an interrupted wait just repeats.
    // SAFETY: `watched` is one valid `pollfd` and the count passed is 1.
    unsafe { libc::poll(&mut watched, 1, millis) };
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
    use super::super::protocol::{Item, TEXT};
    use super::super::server::{tests::connect, ClipboardServer};
    use super::*;
    use crate::daemon::auth::{Token, TOKEN_LEN};
    use std::io::Read;
    use std::os::fd::FromRawFd;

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
    fn a_source_that_is_slow_to_write_is_waited_for() {
        let mut ends = [0; 2];
        // SAFETY: `ends` has room for the two descriptors `pipe2` returns.
        assert_eq!(
            unsafe { libc::pipe2(ends.as_mut_ptr(), libc::O_NONBLOCK) },
            0
        );
        // SAFETY: both descriptors are new and owned by nothing else.
        let (reader, writer) =
            unsafe { (OwnedFd::from_raw_fd(ends[0]), OwnedFd::from_raw_fd(ends[1])) };
        let source = thread::spawn(move || {
            thread::sleep(Duration::from_millis(150));
            let mut writer = std::fs::File::from(writer);
            writer.write_all(b"the image").unwrap();
        });
        assert_eq!(
            read_limited(reader, 1024).unwrap(),
            Some(b"the image".to_vec())
        );
        source.join().unwrap();
    }

    #[test]
    fn data_over_the_limit_is_not_returned() {
        let mut ends = [0; 2];
        // SAFETY: as above.
        assert_eq!(
            unsafe { libc::pipe2(ends.as_mut_ptr(), libc::O_NONBLOCK) },
            0
        );
        // SAFETY: as above.
        let (reader, writer) =
            unsafe { (OwnedFd::from_raw_fd(ends[0]), OwnedFd::from_raw_fd(ends[1])) };
        std::fs::File::from(writer).write_all(&[1u8; 100]).unwrap();
        assert_eq!(read_limited(reader, 10).unwrap(), None);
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
        assert_eq!(Clip::read(&mut apps[1]).unwrap(), copy);
        assert_eq!(Clip::read(&mut apps[2]).unwrap(), copy);
        assert_eq!(*lock(&lasts[1]), Some(copy.clone()));
        assert_eq!(*lock(&lasts[0]), None);
        apps[0]
            .set_read_timeout(Some(Duration::from_millis(200)))
            .unwrap();
        assert!(Clip::read(&mut apps[0]).is_err());
        for id in ids {
            leave(id);
        }
    }
}
