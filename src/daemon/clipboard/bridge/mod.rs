//! The computer's side: the portal's clipboard, which tells when something is copied and asks for
//! it, and hands out what the device copied when it is pasted. It also passes what one device
//! copies on to the others, so the last copy anywhere is the clipboard everywhere.

use super::protocol::{Clip, HTML, PNG, RELAYED};
use super::server::Outgoing;
use crate::daemon::sync::lock;
use crate::daemon::DaemonError;
use ashpd::desktop::clipboard::{Clipboard, RequestClipboardOptions, SetSelectionOptions};
use ashpd::desktop::remote_desktop::RemoteDesktop;
use ashpd::desktop::Session;
use futures_util::StreamExt;
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;
mod portal;
use portal::{deliver, read_selection};
mod peers;
use peers::{forward, join, leave};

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

#[cfg(test)]
mod tests {
    use super::super::protocol::{Item, TEXT};
    use super::super::server::{tests::connect, ClipboardServer};
    use super::*;
    use crate::daemon::auth::{Token, TOKEN_LEN};
    use std::io::Read;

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
