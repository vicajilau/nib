//! The camera's server against a device that plays the part of the app: it connects the way the
//! app does, films what a test pattern encoder makes, and listens to what the computer says.

use super::pipeline::{Output, HEIGHT, WIDTH};
use super::protocol::{FromDevice, Mode};
use super::*;
use crate::daemon::auth::TOKEN_LEN;
use gstreamer::prelude::*;
use std::sync::mpsc::{self, Receiver};

fn token() -> Token {
    Token::from_bytes([5; TOKEN_LEN])
}

fn mode(width: u32, height: u32) -> Mode {
    Mode {
        width,
        height,
        fps: 30,
    }
}

fn both() -> Cameras {
    Cameras::new(
        vec![mode(1920, 1080), mode(1280, 720)],
        vec![mode(1280, 720)],
    )
}

/// A server on a free port, with its camera tapped, and the tap.
fn tapped(cameras: &Cameras, facing: Facing) -> (CameraServer, Receiver<Vec<u8>>) {
    let mut server = CameraServer::bind(token()).expect("a port");
    let (tx, rx) = mpsc::channel();
    server
        .enable_to(None, || Output::Tap(tx), facing, cameras)
        .expect("the camera");
    (server, rx)
}

/// Connects the way the app does: to the port, saying the token first.
fn connect(server: &CameraServer) -> TcpStream {
    let mut stream = TcpStream::connect(("127.0.0.1", server.port())).expect("connected");
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    token().present(&mut stream).unwrap();
    stream
}

/// One message the computer sent: its kind and its payload, or `None` if it closed instead.
fn read_message(stream: &mut TcpStream) -> Option<(u8, Vec<u8>)> {
    let mut header = [0u8; protocol::HEADER];
    stream.read_exact(&mut header).ok()?;
    let len = u32::from_le_bytes(header[1..].try_into().unwrap()) as usize;
    let mut payload = vec![0; len];
    stream.read_exact(&mut payload).ok()?;
    Some((header[0], payload))
}

/// Whether this machine can make and read H.264, which most of these tests need.
fn can_film() -> bool {
    if gstreamer::init().is_err() || pipeline::decoder().is_none() {
        eprintln!("skipped: there is no H.264 decoder");
        return false;
    }
    if encoder().is_none() {
        eprintln!("skipped: there is no H.264 encoder");
        return false;
    }
    true
}

fn encoder() -> Option<&'static str> {
    [
        "x264enc tune=zerolatency speed-preset=ultrafast key-int-max=15 bframes=0",
        "openh264enc gop-size=15",
    ]
    .into_iter()
    .find(|e| gstreamer::ElementFactory::find(e.split(' ').next().unwrap()).is_some())
}

/// What a camera sees (colour bars) as coded frames: whether each is a key frame, and its bytes.
fn film(frames: u32) -> Vec<(bool, Vec<u8>)> {
    let pipeline = gstreamer::parse::launch(&format!(
        "videotestsrc num-buffers={frames} ! \
         video/x-raw,width={WIDTH},height={HEIGHT},framerate=30/1 ! videoconvert ! {} ! \
         h264parse ! video/x-h264,stream-format=byte-stream,alignment=au ! \
         appsink name=out sync=false",
        encoder().expect("an encoder")
    ))
    .unwrap();
    let sink = pipeline
        .downcast_ref::<gstreamer::Pipeline>()
        .unwrap()
        .by_name("out")
        .unwrap()
        .downcast::<gstreamer_app::AppSink>()
        .unwrap();
    pipeline.set_state(gstreamer::State::Playing).unwrap();
    let mut out = Vec::new();
    while let Ok(sample) = sink.pull_sample() {
        let buffer = sample.buffer().unwrap();
        let key = !buffer.flags().contains(gstreamer::BufferFlags::DELTA_UNIT);
        out.push((key, buffer.map_readable().unwrap().as_slice().to_vec()));
    }
    pipeline.set_state(gstreamer::State::Null).unwrap();
    out
}

/// Sends frames the way a camera does, 30 a second, and returns when they are all sent.
fn send(stream: &mut TcpStream, frames: &[(bool, Vec<u8>)], first: u64) {
    let started = Instant::now();
    for (i, (key, data)) in frames.iter().enumerate() {
        let message = FromDevice::Frame {
            micros: (first + i as u64) * 33_333,
            key: *key,
            data: data.clone(),
        };
        stream.write_all(&message.encode()).unwrap();
        let due = Duration::from_micros((i as u64 + 1) * 33_333);
        if let Some(wait) = due.checked_sub(started.elapsed()) {
            thread::sleep(wait);
        }
    }
}

/// The pictures that come out until `want` says one is what is wanted, or a few seconds pass.
fn wait_for(rx: &Receiver<Vec<u8>>, want: impl Fn(&[u8]) -> bool) -> Option<Vec<u8>> {
    let end = Instant::now() + Duration::from_secs(5);
    while Instant::now() < end {
        if let Ok(picture) = rx.recv_timeout(Duration::from_millis(100)) {
            if want(&picture) {
                return Some(picture);
            }
        }
    }
    None
}

/// The luma of the pixel at `x`, `y` of a picture.
fn luma(picture: &[u8], x: u32, y: u32) -> u8 {
    picture[(y * WIDTH + x) as usize]
}

#[test]
fn a_camera_that_is_off_closes_the_connection_without_a_word() {
    let mut server = CameraServer::bind(token()).expect("a port");
    let mut tablet = connect(&server);
    assert!(read_message(&mut tablet).is_none());
    server.shutdown(false);
}

#[test]
fn a_connection_that_does_not_present_the_token_is_not_served() {
    if !can_film() {
        return;
    }
    let (server, _rx) = tapped(&both(), Facing::Front);
    let mut stranger = TcpStream::connect(("127.0.0.1", server.port())).unwrap();
    stranger
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    stranger.write_all(&[9; TOKEN_LEN]).unwrap();
    assert!(read_message(&mut stranger).is_none());
}

#[test]
fn the_app_is_told_which_camera_and_how_to_film() {
    if !can_film() {
        return;
    }
    let (server, _rx) = tapped(&both(), Facing::Front);
    let mut tablet = connect(&server);
    let (kind, payload) = read_message(&mut tablet).expect("what to film");
    assert_eq!(kind, 1);
    assert_eq!(
        String::from_utf8(payload).unwrap(),
        "facing=front\nwidth=1280\nheight=720\nfps=30\nkbps=4000\n"
    );
}

#[test]
fn a_device_with_one_camera_gets_that_one_whichever_was_asked_for() {
    if !can_film() {
        return;
    }
    let only_back = Cameras::new(vec![], vec![mode(1280, 720)]);
    let (server, _rx) = tapped(&only_back, Facing::Front);
    let mut tablet = connect(&server);
    let (_, payload) = read_message(&mut tablet).expect("what to film");
    assert!(String::from_utf8(payload)
        .unwrap()
        .starts_with("facing=back\n"));
}

#[test]
fn a_device_that_says_it_has_no_camera_cannot_be_one() {
    let mut server = CameraServer::bind(token()).expect("a port");
    let (tx, _rx) = mpsc::channel();
    let result = server.enable_to(None, || Output::Tap(tx), Facing::Front, &Cameras::default());
    assert!(result.is_err());
}

#[test]
fn what_the_device_films_comes_out_as_the_camera_and_black_comes_back() {
    if !can_film() {
        return;
    }
    let (server, rx) = tapped(&both(), Facing::Front);
    let mut tablet = connect(&server);
    read_message(&mut tablet).expect("what to film");
    // Black at first, with nothing filmed yet.
    assert_eq!(
        luma(&rx.recv_timeout(Duration::from_secs(3)).unwrap(), 5, 5),
        16
    );

    let frames = film(60);
    send(&mut tablet, &frames, 0);
    // The colour bars are not black anywhere near the corner.
    let seen = wait_for(&rx, |p| luma(p, 5, 5) != 16);
    assert!(seen.is_some(), "the picture came out");

    // The device goes quiet, as when its app is put away: the camera goes black, and is still there.
    assert!(wait_for(&rx, |p| luma(p, 5, 5) == 16).is_some());
}

#[test]
fn turning_the_device_turns_the_picture_and_keeps_its_size() {
    if !can_film() {
        return;
    }
    let (server, rx) = tapped(&both(), Facing::Front);
    let mut tablet = connect(&server);
    read_message(&mut tablet).expect("what to film");
    let frames = film(60);

    // Upright as it is: the bars reach the edges.
    send(&mut tablet, &frames[..30], 0);
    let upright = wait_for(&rx, |p| luma(p, 2, 360) != 16).expect("upright");
    assert_eq!(upright.len(), (WIDTH * HEIGHT * 3 / 2) as usize);

    // Turned a quarter: the picture is tall now, so it is fitted with black at the sides.
    tablet
        .write_all(&FromDevice::Rotation(90).encode())
        .unwrap();
    send(&mut tablet, &frames[30..], 30);
    let turned = wait_for(&rx, |p| luma(p, 2, 360) == 16 && luma(p, 640, 360) != 16)
        .expect("turned, with black at the sides");
    assert_eq!(turned.len(), upright.len());
}

#[test]
fn a_link_that_falls_behind_makes_the_computer_ask_for_less() {
    if !can_film() {
        return;
    }
    let (server, _rx) = tapped(&both(), Facing::Front);
    let mut tablet = connect(&server);
    read_message(&mut tablet).expect("what to film");
    let frames = film(75);

    send(&mut tablet, &frames[..30], 0);
    // The link stalls for a while and what was queued behind comes all at once: the frames
    // arrive late by about what the stall took, and later and later.
    thread::sleep(Duration::from_millis(700));
    send(&mut tablet, &frames[30..40], 30);

    let (kind, payload) = read_message(&mut tablet).expect("a message from the computer");
    assert_eq!(kind, 2, "a new bitrate");
    let kbps = u32::from_le_bytes(payload.try_into().unwrap());
    assert!((MIN_KBPS..MAX_KBPS).contains(&kbps), "{kbps}");
}

#[test]
fn asking_for_the_other_camera_closes_the_connection_so_the_app_comes_back_for_it() {
    if !can_film() {
        return;
    }
    let (mut server, _rx) = tapped(&both(), Facing::Front);
    let mut tablet = connect(&server);
    read_message(&mut tablet).expect("what to film");
    let (tx, _unused) = mpsc::channel();
    server
        .enable_to(None, || Output::Tap(tx), Facing::Back, &both())
        .unwrap();
    assert!(
        read_message(&mut tablet).is_none(),
        "the old connection is closed"
    );

    let mut tablet = connect(&server);
    let (_, payload) = read_message(&mut tablet).expect("what to film");
    assert!(String::from_utf8(payload)
        .unwrap()
        .starts_with("facing=back\n"));
}

#[test]
fn switching_the_camera_off_closes_it_and_the_app_is_refused_again() {
    if !can_film() {
        return;
    }
    let (mut server, _rx) = tapped(&both(), Facing::Front);
    let mut tablet = connect(&server);
    read_message(&mut tablet).expect("what to film");
    server.disable();
    assert!(read_message(&mut tablet).is_none());
    let mut again = connect(&server);
    assert!(read_message(&mut again).is_none());
}

#[test]
fn what_is_not_video_ends_the_connection_and_the_camera_goes_on() {
    if !can_film() {
        return;
    }
    let (server, rx) = tapped(&both(), Facing::Front);
    let mut tablet = connect(&server);
    read_message(&mut tablet).expect("what to film");
    // Not a message at all.
    tablet.write_all(&[7; 64]).unwrap();
    let mut huge = vec![2];
    huge.extend_from_slice(&u32::MAX.to_le_bytes());
    // The computer may have hung up already.
    let _ = tablet.write_all(&huge);
    assert!(read_message(&mut tablet).is_none());
    // The camera is still being published.
    assert!(rx.recv_timeout(Duration::from_secs(3)).is_ok());
}

/// Whether a PipeWire server is running for this user, which the test of the real camera needs.
fn pipewire_is_running() -> bool {
    std::env::var_os("XDG_RUNTIME_DIR")
        .map(|dir| std::path::Path::new(&dir).join("pipewire-0").exists())
        .unwrap_or(false)
        && gstreamer::ElementFactory::find("pipewiresink").is_some()
        && gstreamer::ElementFactory::find("pipewiresrc").is_some()
}

#[test]
fn the_camera_is_listed_as_a_camera_and_gives_pictures_to_whoever_uses_it() {
    if !can_film() || !pipewire_is_running() {
        eprintln!("skipped: there is no PipeWire to publish a camera in");
        return;
    }
    let mut server = CameraServer::bind(token()).expect("a port");
    let name = format!("Nib test camera {}", std::process::id());
    server
        .enable("nib-test-camera", &name, Facing::Front, &both())
        .expect("the camera");

    // Look for it as a program that lists cameras does, among PipeWire's only: the computer's
    // own webcams are none of this test's business.
    let Some(factory) = gstreamer::DeviceProviderFactory::find("pipewiredeviceprovider") else {
        eprintln!("skipped: GStreamer has no PipeWire device provider");
        return;
    };
    let provider = factory.get().expect("the device provider");
    provider.start().expect("the device provider starts");
    let end = Instant::now() + Duration::from_secs(5);
    let device = loop {
        let found = provider
            .devices()
            .into_iter()
            .find(|device| device.display_name() == name.as_str());
        if let Some(device) = found {
            break device;
        }
        assert!(Instant::now() < end, "the camera is not among the cameras");
        thread::sleep(Duration::from_millis(100));
    };
    assert!(device.has_classes("Video/Source"));

    // And read from it as one does.
    let source = device.create_element(Some("source")).expect("a source");
    let sink = gstreamer::ElementFactory::make("appsink")
        .property("sync", false)
        .build()
        .unwrap();
    let pipeline = gstreamer::Pipeline::new();
    pipeline.add_many([&source, &sink]).unwrap();
    // A program picks the format it reads; this one reads what the camera offers, YUY2.
    let caps = gstreamer::ElementFactory::make("capsfilter")
        .property(
            "caps",
            gstreamer::Caps::builder("video/x-raw")
                .field("format", "YUY2")
                .build(),
        )
        .build()
        .unwrap();
    pipeline.add(&caps).unwrap();
    gstreamer::Element::link_many([&source, &caps, &sink]).unwrap();
    if pipeline.set_state(gstreamer::State::Playing).is_err() {
        let bus = pipeline.bus().unwrap();
        let message = bus
            .timed_pop_filtered(
                gstreamer::ClockTime::from_seconds(2),
                &[gstreamer::MessageType::Error],
            )
            .map(|m| format!("{m:?}"));
        panic!("it would not play: {message:?}");
    }
    let sink = sink.downcast::<gstreamer_app::AppSink>().unwrap();
    let mut pictures = 0;
    let mut size = None;
    let end = Instant::now() + Duration::from_secs(3);
    while Instant::now() < end && pictures < 20 {
        if let Some(sample) = sink.try_pull_sample(gstreamer::ClockTime::from_mseconds(500)) {
            pictures += 1;
            let caps = sample.caps().unwrap().structure(0).unwrap().to_owned();
            size = Some((
                caps.get::<i32>("width").unwrap(),
                caps.get::<i32>("height").unwrap(),
            ));
        }
    }
    pipeline.set_state(gstreamer::State::Null).unwrap();
    provider.stop();
    assert!(pictures >= 20, "{pictures} pictures came out");
    assert_eq!(size, Some((WIDTH as i32, HEIGHT as i32)));
    server.shutdown(false);
}

#[test]
fn a_camera_whose_stream_ended_stays_for_its_device_and_goes_when_asked_to() {
    if !can_film() {
        return;
    }
    let key = "nib-test-device-that-comes-back-camera";
    let (tx, rx) = mpsc::channel();
    let mut server = CameraServer::bind(token()).expect("a port");
    server
        .enable_to(Some(key), || Output::Tap(tx), Facing::Front, &both())
        .expect("the camera");
    // The stream ends, as when the cable is pulled out: the picture goes on, black.
    server.shutdown(true);
    drop(server);
    assert!(rx.recv_timeout(Duration::from_secs(3)).is_ok());

    // The device comes back: the camera it finds is the one that was left, not a new one.
    let mut server = CameraServer::bind(token()).expect("a port");
    server
        .enable_to(
            Some(key),
            || panic!("the camera was made again instead of taken back"),
            Facing::Front,
            &both(),
        )
        .expect("the camera taken back");
    assert!(rx.recv_timeout(Duration::from_secs(3)).is_ok());

    // Switched off on purpose it goes at once, and nothing is left for the next time.
    server.disable();
    assert!(take_kept(key).is_none());

    // A stream the user stopped takes its camera with it.
    let (tx, _rx) = mpsc::channel();
    let mut server = CameraServer::bind(token()).expect("a port");
    server
        .enable_to(Some(key), || Output::Tap(tx), Facing::Front, &both())
        .expect("the camera");
    server.shutdown(false);
    assert!(take_kept(key).is_none());
}
