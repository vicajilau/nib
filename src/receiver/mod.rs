//! This computer as the display: other computers that Nib is paired with can use its screen as an
//! extra one.
//!
//! It is the other end of what the rest of the program does. The device's side of the protocol is
//! in `nib-core`; this is what a computer adds to it: its own identity and the computers it trusts,
//! the announcement on the network, and the decoding of the video it is sent.
//!
//! Nothing here touches the window. What happens is reported as [`Event`]s, and the pictures come
//! on a channel, so that whatever shows them decides how.
pub mod input;
pub mod pointer;
pub mod shared;
pub mod sound;
pub mod video;

use input::{Input, INPUT_PORT, PACKET_LEN};
use nib_core::clipboard::{Clip, SYNCING};
use nib_core::mux::{DeviceMux, Greeting};
use nib_core::wifi::device::{DeviceServer, Link, Listener, WINDOW};
use nib_core::wifi::discovery::Advertiser;
use nib_core::wifi::identity::{Fingerprint, Identity};
use nib_core::wifi::trust::{TrustStore, TrustedDevice};
use sound::{Player, SOUND_PORT};
use std::io::Write;
use std::io::{self, Read};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver as Inbox, Sender, SyncSender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;
use video::{Decoder, Picture};

/// The port the computer serves its video on.
const VIDEO_PORT: u16 = 6000;
/// How long to wait before asking for the video again when it could not be had.
const RETRY: Duration = Duration::from_secs(1);
/// The port the computer shares its clipboard on.
const CLIPBOARD_PORT: u16 = 6004;
/// How much of what the user does can wait to be sent before the oldest is let go.
const INPUT_QUEUE: usize = 512;
/// How many copies can wait to be sent.
const COPY_QUEUE: usize = 4;
/// How long to wait for the computer to say something before looking at what is to be sent.
const LISTEN: Duration = Duration::from_millis(200);

/// The size of the screen that is being offered, which the stream will have.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Screen {
    pub width: u32,
    pub height: u32,
}

/// What happens that the window needs to know about.
pub enum Event {
    /// A computer is pairing: whether the user says this code is the one it shows, to be answered
    /// on `decide`. Not answering within the time given counts as no.
    PairingCode { code: String, decide: Sender<bool> },
    /// The pairing ended, with the name of the computer if it worked.
    PairingEnded(Option<String>),
    /// A computer forgot this one, so the list of those it trusts changed.
    PairedChanged,
    /// A computer started streaming to this one.
    Streaming,
    /// The computer that was streaming is gone.
    StreamEnded,
    /// The streaming computer copied something: it is what the clipboard of this one should hold.
    Copied(Clip),
}

/// Everything the listener needs, shared with the server's threads.
struct Inner {
    events: Sender<Event>,
    pictures: SyncSender<Picture>,
    screen: Screen,
    name: String,
    streaming: Arc<AtomicBool>,
    /// The link of the computer that is streaming, to end it from here.
    current: Mutex<Option<Arc<Link>>>,
    /// Where what the user does goes, while a computer is streaming.
    input: Arc<Mutex<Option<SyncSender<[u8; PACKET_LEN]>>>>,
    /// Where what is copied here goes, while a computer is streaming.
    copies: Arc<Mutex<Option<SyncSender<Clip>>>>,
    advertiser: Mutex<Option<Advertiser>>,
}

impl Inner {
    /// Announces the computer again, with its name only while a pairing is being waited for.
    fn announce(&self, pairing: bool) {
        if let Some(advertiser) = self
            .advertiser
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_mut()
        {
            let name = pairing.then_some(self.name.as_str());
            if let Err(e) = advertiser.announce(name) {
                tracing::warn!("Couldn't announce this computer on the network: {e}");
            }
        }
    }
}

impl Listener for Inner {
    fn confirm_pairing(&self, code: &str, within: Duration) -> bool {
        let (decide, answer) = mpsc::channel();
        let event = Event::PairingCode {
            code: code.to_string(),
            decide,
        };
        if self.events.send(event).is_err() {
            return false;
        }
        answer.recv_timeout(within).unwrap_or(false)
    }

    fn pairing_ended(&self, paired: Option<&str>) {
        // The window admitted one attempt: it is closed whatever came of it.
        self.announce(false);
        let _ = self
            .events
            .send(Event::PairingEnded(paired.map(str::to_string)));
    }

    fn stream(&self, link: Arc<Link>, _computer: Fingerprint) -> Result<(), Arc<Link>> {
        self.streaming.store(true, Ordering::SeqCst);
        *self.current.lock().unwrap_or_else(|e| e.into_inner()) = Some(link.clone());
        let _ = self.events.send(Event::Streaming);
        let session = Session {
            link,
            screen: self.screen,
            name: self.name.clone(),
            pictures: self.pictures.clone(),
            events: self.events.clone(),
            streaming: self.streaming.clone(),
            input: self.input.clone(),
            copies: self.copies.clone(),
        };
        thread::spawn(move || session.run());
        Ok(())
    }

    fn busy(&self) -> bool {
        self.streaming.load(Ordering::SeqCst)
    }

    fn paired_changed(&self) {
        let _ = self.events.send(Event::PairedChanged);
    }
}

/// What a computer is doing to this one while it streams: greeting it, and then asking for its
/// video until the link ends.
struct Session {
    link: Arc<Link>,
    screen: Screen,
    name: String,
    pictures: SyncSender<Picture>,
    events: Sender<Event>,
    streaming: Arc<AtomicBool>,
    input: Arc<Mutex<Option<SyncSender<[u8; PACKET_LEN]>>>>,
    copies: Arc<Mutex<Option<SyncSender<Clip>>>>,
}

impl Session {
    fn run(self) {
        let greeting = Greeting {
            name: self.name.clone(),
            is_tablet: false,
            width: self.screen.width,
            height: self.screen.height,
            id: None,
        };
        let (writer, reader) = (self.link.clone(), self.link.clone());
        let mux = DeviceMux::start(
            move |bytes| writer.write_all(bytes),
            move |stop, on_data| reader.read_loop(stop, on_data),
            &greeting,
        );
        let (sender, queue) = mpsc::sync_channel(INPUT_QUEUE);
        *self.input.lock().unwrap_or_else(|e| e.into_inner()) = Some(sender);
        let (copy_sender, copy_queue) = mpsc::sync_channel(COPY_QUEUE);
        *self.copies.lock().unwrap_or_else(|e| e.into_inner()) = Some(copy_sender);
        thread::scope(|scope| {
            let mux = &mux;
            let this = &self;
            scope.spawn(move || this.share_clipboard(mux, &copy_queue));
            scope.spawn(move || Self::send_input(mux, &queue));
            scope.spawn(move || Self::play_sound(mux));
            match Decoder::new() {
                Ok(decoder) => self.show_video(mux, &decoder),
                Err(e) => {
                    tracing::warn!("This computer cannot show the video: {e}");
                    while mux.is_alive() {
                        thread::sleep(RETRY);
                    }
                }
            }
        });
        *self.input.lock().unwrap_or_else(|e| e.into_inner()) = None;
        *self.copies.lock().unwrap_or_else(|e| e.into_inner()) = None;
        self.link.close();
        drop(mux);
        self.streaming.store(false, Ordering::SeqCst);
        let _ = self.events.send(Event::StreamEnded);
    }

    /// Sends what the user does to the computer, over its input channel, which it is asked for
    /// again if it could not be had. Ends with the link.
    fn send_input(mux: &DeviceMux, queue: &Inbox<[u8; PACKET_LEN]>) {
        let mut channel = None;
        while mux.is_alive() {
            let Ok(packet) = queue.recv_timeout(RETRY) else {
                continue;
            };
            if channel.is_none() {
                channel = mux.open(INPUT_PORT).ok();
            }
            if let Some(open) = channel.as_mut() {
                if open.write_all(&packet).is_err() {
                    channel = None;
                }
            }
        }
    }

    /// Shares the clipboard with the computer, if it is sharing its own: what it copies is reported
    /// as an event, and what is copied here is sent. The computer serves the port only when the user
    /// has switched this on there, so a refusal is the normal case and is asked again later.
    fn share_clipboard(&self, mux: &DeviceMux, queue: &Inbox<Clip>) {
        while mux.is_alive() {
            if let Ok(mut channel) = mux.open(CLIPBOARD_PORT) {
                channel.set_read_timeout(Some(LISTEN));
                if self.exchange_copies(mux, &mut channel, queue).is_err() {
                    tracing::debug!("The clipboard is no longer shared");
                }
            }
            thread::sleep(RETRY);
        }
    }

    fn exchange_copies(
        &self,
        mux: &DeviceMux,
        channel: &mut nib_core::mux::Channel,
        queue: &Inbox<Clip>,
    ) -> io::Result<()> {
        let mut first = [0u8; 1];
        // The computer says it is sharing before anything is sent to it.
        loop {
            match channel.read_exact(&mut first) {
                Ok(()) if first[0] == SYNCING => break,
                Ok(()) => return Err(io::ErrorKind::InvalidData.into()),
                Err(e) if e.kind() == io::ErrorKind::TimedOut && mux.is_alive() => {}
                Err(e) => return Err(e),
            }
        }
        loop {
            while let Ok(clip) = queue.try_recv() {
                clip.write(channel)?;
            }
            match channel.read(&mut first) {
                Ok(0) => return Ok(()),
                Ok(_) => {
                    // A copy has started: the rest of it is not waited for as a quiet link is.
                    channel.set_read_timeout(Some(Duration::from_secs(10)));
                    let clip = Clip::read(&mut (&first[..]).chain(&mut *channel));
                    channel.set_read_timeout(Some(LISTEN));
                    let _ = self.events.send(Event::Copied(clip?));
                }
                Err(e) if e.kind() == io::ErrorKind::TimedOut => {}
                Err(e) => return Err(e),
            }
        }
    }

    /// Plays the sound the computer sends, asking for it again if it stops: the computer serves
    /// it only while the user has sound switched on there. Without a way to play, it is skipped.
    fn play_sound(mux: &DeviceMux) {
        let mut player = match Player::new() {
            Ok(player) => player,
            Err(e) => {
                tracing::warn!("This computer cannot play the sound: {e}");
                return;
            }
        };
        let mut samples = vec![0u8; 16 * 1024];
        while mux.is_alive() {
            if let Ok(mut channel) = mux.open(SOUND_PORT) {
                channel.set_read_timeout(Some(Duration::from_secs(2)));
                loop {
                    match channel.read(&mut samples) {
                        Ok(0) => break,
                        Ok(n) => {
                            if player.push(&samples[..n]).is_err() {
                                return;
                            }
                        }
                        Err(e) if e.kind() == io::ErrorKind::TimedOut => {}
                        Err(_) => break,
                    }
                }
            }
            thread::sleep(RETRY);
        }
    }

    /// Asks for the video, shows what comes, and asks again if it stops, for as long as the link
    /// is up: the computer opens its video once the screen is ready, which can be after it greets.
    fn show_video(&self, mux: &DeviceMux, decoder: &Decoder) {
        while mux.is_alive() {
            match mux.open(VIDEO_PORT) {
                Ok(mut channel) => {
                    channel.set_read_timeout(Some(Duration::from_secs(2)));
                    let outcome = self.read_pictures(&mut channel, decoder);
                    tracing::debug!("The video stopped: {outcome:?}");
                }
                Err(e) => tracing::debug!("The video could not be asked for: {e}"),
            }
            thread::sleep(RETRY);
        }
    }

    fn read_pictures(&self, channel: &mut impl Read, decoder: &Decoder) -> io::Result<()> {
        let mut length = [0u8; 4];
        loop {
            match channel.read_exact(&mut length) {
                Ok(()) => {}
                // A quiet link is not a lost one: the computer sends nothing when there is nothing
                // new to show. A lost one ends the channel, which reads as the end of the data.
                Err(e) if e.kind() == io::ErrorKind::TimedOut => continue,
                Err(e) => return Err(e),
            }
            let size = u32::from_be_bytes(length) as usize;
            if size == 0 || size > video::MAX_ACCESS_UNIT {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "a bad picture size",
                ));
            }
            let mut unit = vec![0u8; size];
            loop {
                match channel.read_exact(&mut unit) {
                    Ok(()) => break,
                    Err(e) if e.kind() == io::ErrorKind::TimedOut => {}
                    Err(e) => return Err(e),
                }
            }
            decoder.push(&unit).map_err(io::Error::other)?;
            while let Some(picture) = decoder.pull(Duration::from_millis(5)) {
                // The window shows the newest, so an old one is not worth waiting for.
                let _ = self.pictures.try_send(picture);
            }
        }
    }
}

/// This computer, listening for the ones that may use it as a display.
pub struct Receiver {
    server: DeviceServer,
    inner: Arc<Inner>,
    trust: Arc<Mutex<TrustStore>>,
    /// Which computer this is, as the tests ask for it.
    #[cfg_attr(not(test), allow(dead_code))]
    fingerprint: Fingerprint,
}

impl Receiver {
    /// Starts listening, and announces this computer on the network. `dir` is where the identity
    /// and the list of trusted computers are kept. Returns what the window follows: the events
    /// and the pictures.
    pub fn start(
        dir: &Path,
        name: String,
        screen: Screen,
    ) -> io::Result<(Self, Inbox<Event>, Inbox<Picture>)> {
        let identity = Identity::load_or_create(dir, "Nib")?;
        let trust = Arc::new(Mutex::new(TrustStore::load(dir.join("trusted_computers"))?));
        let (events, event_inbox) = mpsc::channel();
        let (pictures, picture_inbox) = mpsc::sync_channel(2);
        let inner = Arc::new(Inner {
            events,
            pictures,
            screen,
            name: name.clone(),
            streaming: Arc::default(),
            current: Mutex::new(None),
            input: Arc::default(),
            copies: Arc::default(),
            advertiser: Mutex::new(None),
        });
        let server = DeviceServer::start(&identity, trust.clone(), name, inner.clone())?;
        match Advertiser::start(server.port(), &identity.fingerprint()) {
            Ok(advertiser) => {
                *inner.advertiser.lock().unwrap_or_else(|e| e.into_inner()) = Some(advertiser);
            }
            Err(e) => tracing::warn!("This computer cannot be found on the network: {e}"),
        }
        let receiver = Self {
            server,
            inner,
            trust,
            fingerprint: identity.fingerprint(),
        };
        Ok((receiver, event_inbox, picture_inbox))
    }

    /// The port computers connect to.
    #[cfg(test)]
    pub fn port(&self) -> u16 {
        self.server.port()
    }

    /// Lets one new computer pair during the next two minutes, and says so on the network.
    pub fn open_pairing_window(&self) {
        self.server.open_pairing_window();
        self.inner.announce(true);
        let inner = self.inner.clone();
        thread::spawn(move || {
            thread::sleep(WINDOW + Duration::from_secs(1));
            inner.announce(false);
        });
    }

    #[cfg(test)]
    pub fn pairing_window_is_open(&self) -> bool {
        self.server.pairing_window_is_open()
    }

    /// The computers that may use this one as a display.
    pub fn trusted(&self) -> Vec<TrustedDevice> {
        self.trust
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .devices()
            .to_vec()
    }

    /// Sends what the user did in the window to the computer that is streaming. When nothing is
    /// streaming, or the link cannot keep up, it is let go.
    pub fn send(&self, input: Input) {
        let Some(packet) = input.packet() else {
            return;
        };
        if let Some(queue) = self
            .inner
            .input
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
        {
            let _ = queue.try_send(packet);
        }
    }

    /// Sends what was copied here to the computer that is streaming. When nothing is streaming, or
    /// the computer is not sharing its clipboard, it is let go.
    pub fn copied(&self, clip: Clip) {
        if let Some(queue) = self
            .inner
            .copies
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
        {
            let _ = queue.try_send(clip);
        }
    }

    /// Ends the stream of the computer that is using this one, if any.
    pub fn end_stream(&self) {
        let link = self
            .inner
            .current
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        if let Some(link) = link {
            link.close();
        }
    }

    /// Stops trusting a computer.
    pub fn forget(&self, computer: &Fingerprint) -> io::Result<bool> {
        self.trust
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(computer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::daemon::auth::{Token, TOKEN_LEN};
    use crate::daemon::wifi::bridge::{pair, probe, WifiBridge};
    use std::collections::HashMap;
    use std::io::Write;
    use std::net::{SocketAddr, TcpListener};

    fn temp(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("nib-receiver-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn start(tag: &str) -> (Receiver, Inbox<Event>, Inbox<Picture>, SocketAddr) {
        let screen = Screen {
            width: 1280,
            height: 720,
        };
        let (receiver, events, pictures) =
            Receiver::start(&temp(tag), "The display".into(), screen).unwrap();
        let addr = ([127, 0, 0, 1], receiver.port()).into();
        (receiver, events, pictures, addr)
    }

    fn next(events: &Inbox<Event>) -> Event {
        events.recv_timeout(Duration::from_secs(5)).unwrap()
    }

    #[test]
    fn a_computer_that_is_not_trusted_is_not_known_and_cannot_pair_without_the_window() {
        let (receiver, _events, _pictures, addr) = start("closed");
        let computer = Identity::generate("computer").unwrap();
        assert!(!probe(addr, &computer, receiver.fingerprint).unwrap());
        assert!(pair(addr, &computer, "The computer", |_| true).is_err());
        assert!(receiver.trusted().is_empty());
    }

    /// A computer pairing with the display, the display's user agreeing.
    fn pairing(
        receiver: &Receiver,
        events: &Inbox<Event>,
        addr: SocketAddr,
        computer: Arc<Identity>,
    ) -> crate::daemon::wifi::bridge::PairedDevice {
        receiver.open_pairing_window();
        assert!(receiver.pairing_window_is_open());
        let pairing = thread::spawn(move || pair(addr, &computer, "The computer", |_| true));
        let Event::PairingCode { code, decide } = next(events) else {
            panic!("the display was not asked about the code");
        };
        assert_eq!(code.len(), 6);
        decide.send(true).unwrap();
        let paired = pairing.join().unwrap().unwrap();
        assert!(matches!(next(events), Event::PairingEnded(Some(name)) if name == "The computer"));
        assert!(!receiver.pairing_window_is_open());
        paired
    }

    #[test]
    fn a_computer_pairs_through_the_window_and_is_trusted_after() {
        let (receiver, events, _pictures, addr) = start("pair");
        let computer = Arc::new(Identity::generate("computer").unwrap());
        let fingerprint = computer.fingerprint();
        let paired = pairing(&receiver, &events, addr, computer);
        assert_eq!(paired.name, "The display");
        assert_eq!(receiver.trusted().len(), 1);
        assert_eq!(receiver.trusted()[0].fingerprint, fingerprint);
        assert_eq!(receiver.trusted()[0].name, "The computer");
        assert!(receiver.forget(&fingerprint).unwrap());
        assert!(receiver.trusted().is_empty());
    }

    #[test]
    fn a_user_who_says_the_codes_differ_pairs_nobody() {
        let (receiver, events, _pictures, addr) = start("differ");
        let computer = Identity::generate("computer").unwrap();
        receiver.open_pairing_window();
        let pairing = thread::spawn(move || pair(addr, &computer, "The computer", |_| true));
        let Event::PairingCode { decide, .. } = next(&events) else {
            panic!("the display was not asked about the code");
        };
        decide.send(false).unwrap();
        assert!(pairing.join().unwrap().is_err());
        assert!(matches!(next(&events), Event::PairingEnded(None)));
        assert!(receiver.trusted().is_empty());
    }

    #[test]
    fn a_computer_that_is_paired_streams_its_video_and_sees_it_shown() {
        let Some(units) = video::tests::encoded(320, 240, 30) else {
            eprintln!("skipped: there is no H.264 encoder here");
            return;
        };
        if video::decoder_name().is_none() {
            eprintln!("skipped: there is no H.264 decoder here");
            return;
        }
        let (receiver, events, pictures, addr) = start("stream");
        let computer = Arc::new(Identity::generate("computer").unwrap());
        let paired = pairing(&receiver, &events, addr, computer.clone());

        // Streaming: the greeting says what screen is on offer, and the video that is sent is
        // shown.
        let video = TcpListener::bind("127.0.0.1:0").unwrap();
        let input = TcpListener::bind("127.0.0.1:0").unwrap();
        let board = TcpListener::bind("127.0.0.1:0").unwrap();
        let ports = HashMap::from([
            (6004, board.local_addr().unwrap().port()),
            (6000, video.local_addr().unwrap().port()),
            (6001, input.local_addr().unwrap().port()),
        ]);
        let token = Token::from_bytes([5; TOKEN_LEN]);
        let (mut bridge, hello) =
            WifiBridge::connect(addr, &computer, paired.fingerprint, ports, token).unwrap();
        assert_eq!((hello.width, hello.height), (1280, 720));
        assert!(matches!(next(&events), Event::Streaming));

        let (mut accepted, _) = video.accept().unwrap();
        let mut presented = [0u8; TOKEN_LEN];
        std::io::Read::read_exact(&mut accepted, &mut presented).unwrap();
        assert_eq!(presented, [5; TOKEN_LEN]);
        for unit in &units {
            accepted
                .write_all(&(unit.len() as u32).to_be_bytes())
                .unwrap();
            accepted.write_all(unit).unwrap();
        }
        let picture = pictures.recv_timeout(Duration::from_secs(10)).unwrap();
        assert_eq!((picture.width, picture.height), (320, 240));

        // What the user does in the window reaches the computer's input.
        receiver.send(Input::Press { x: 0.5, y: 0.25 });
        let (mut taken, _) = input.accept().unwrap();
        let mut presented = [0u8; TOKEN_LEN];
        std::io::Read::read_exact(&mut taken, &mut presented).unwrap();
        assert_eq!(presented, [5; TOKEN_LEN]);
        let mut packet = [0u8; PACKET_LEN];
        std::io::Read::read_exact(&mut taken, &mut packet).unwrap();
        assert_eq!(packet, Input::Press { x: 0.5, y: 0.25 }.packet().unwrap());

        // The clipboard goes both ways once the computer says it is sharing.
        let (mut shared, _) = board.accept().unwrap();
        let mut presented = [0u8; TOKEN_LEN];
        std::io::Read::read_exact(&mut shared, &mut presented).unwrap();
        let text = |words: &str| Clip {
            items: vec![nib_core::clipboard::Item {
                mime: nib_core::clipboard::TEXT.to_string(),
                data: words.as_bytes().to_vec(),
            }],
        };
        shared.write_all(&[SYNCING]).unwrap();
        text("from the computer").write(&mut shared).unwrap();
        loop {
            if let Event::Copied(clip) = next(&events) {
                assert_eq!(clip, text("from the computer"));
                break;
            }
        }
        receiver.copied(text("from here"));
        assert_eq!(Clip::read(&mut shared).unwrap(), text("from here"));

        // A picture goes the same way, in both directions.
        let picture_clip = |extra: u8| Clip {
            items: vec![nib_core::clipboard::Item {
                mime: nib_core::clipboard::PNG.to_string(),
                data: [&b"\x89PNG\r\n\x1a\n"[..], &[extra; 64][..]].concat(),
            }],
        };
        picture_clip(1).write(&mut shared).unwrap();
        loop {
            if let Event::Copied(clip) = next(&events) {
                assert_eq!(clip, picture_clip(1));
                break;
            }
        }
        receiver.copied(picture_clip(2));
        assert_eq!(Clip::read(&mut shared).unwrap(), picture_clip(2));

        // A second computer is told the display is busy; when the first goes, it is free again.
        assert!(WifiBridge::connect(
            addr,
            &computer,
            paired.fingerprint,
            HashMap::new(),
            Token::from_bytes([6; TOKEN_LEN])
        )
        .is_err());
        bridge.stop();
        while !matches!(next(&events), Event::StreamEnded) {}
    }
}
