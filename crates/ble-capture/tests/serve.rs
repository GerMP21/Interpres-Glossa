// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The whole helper, with other sockets in the place of the kernel and the daemon.

use std::{
    fs, io,
    net::UdpSocket,
    os::{fd::OwnedFd, unix::fs::PermissionsExt},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use interpres_ble_capture::{
    listen, serve,
    wire::{Counts, LARGEST, Order, Reply},
};
use rustix::net::{
    AddressFamily, RecvFlags, SendFlags, SocketAddrUnix, SocketFlags, SocketType, accept, connect,
    recv, send, socket, socketpair,
};

const SENSOR: [u8; 6] = [0xc4, 0x11, 0x22, 0x33, 0x44, 0x55];
const KEYBOARD: [u8; 6] = [0xd0, 0, 0, 0, 0, 0x01];

fn pair(kind: SocketType) -> (OwnedFd, OwnedFd) {
    socketpair(AddressFamily::UNIX, kind, SocketFlags::CLOEXEC, None).expect("it opens")
}

fn announcement(address: [u8; 6]) -> Vec<u8> {
    let address: Vec<_> = address.into_iter().rev().collect();
    let data = [&[0x3e, 12, 0x02, 1, 0, 1], &*address, &[0, 0xc0]].concat();
    let header = [3, 0, data.len() as u16].map(u16::to_le_bytes).concat();
    [header, data].concat()
}

struct Capture {
    daemon: OwnedFd,
    kernel: OwnedFd,
    helper: JoinHandle<io::Result<()>>,
}

fn start(seconds: u16) -> Capture {
    let (daemon, own) = pair(SocketType::SEQPACKET);
    let (kernel, monitor) = pair(SocketType::DGRAM);
    let helper = thread::spawn(move || serve(&own, || Ok(monitor)));
    let capture = Capture {
        daemon,
        kernel,
        helper,
    };
    let address = SENSOR;
    capture.say(Order::Start { address, seconds });
    assert_eq!(capture.next(), Some(Reply::Started));
    capture
}

impl Capture {
    fn say(&self, order: Order) {
        send(&self.daemon, &order.encode(), SendFlags::NOSIGNAL).expect("it is there");
    }

    fn hears(&self, packet: &[u8]) {
        send(&self.kernel, packet, SendFlags::empty()).expect("it is there");
    }

    /// Nothing if it left.
    fn next(&self) -> Option<Reply> {
        let mut message = vec![0; LARGEST];
        let (length, _) = recv(&self.daemon, &mut message[..], RecvFlags::empty()).ok()?;
        (length > 0).then(|| Reply::decode(&message[..length]).expect("it is valid"))
    }

    /// Every packet, the last totals and whether it ended because of the time.
    fn rest(&self) -> (Vec<Vec<u8>>, Counts, bool) {
        let (mut packets, mut last) = (Vec::new(), Counts::default());
        loop {
            match self.next().expect("it says the end") {
                Reply::Packet { data, time_ns, .. } => {
                    assert!(time_ns > 1_700_000_000_000_000_000, "it is of today");
                    packets.push(data);
                }
                Reply::Counts(counts) => last = counts,
                Reply::Ended { late } => return (packets, last, late),
                other => panic!("{other:?}"),
            }
        }
    }
}

#[test]
fn only_the_chosen_device_leaves_the_program() {
    let capture = start(60);
    for address in [SENSOR, KEYBOARD, KEYBOARD, SENSOR] {
        capture.hears(&announcement(address));
    }
    // One whose header lies, and one without any.
    let mut cut = announcement(SENSOR);
    cut.pop();
    capture.hears(&cut);
    capture.hears(&[3, 0]);
    // What happened before the order is still delivered.
    capture.say(Order::Stop);
    let (packets, counts, late) = capture.rest();
    let own = announcement(SENSOR)[6..].to_vec();
    assert_eq!(packets, [own.clone(), own]);
    assert_eq!((counts.others, counts.keys, counts.lost), (4, 0, 0));
    assert!(!late);
    assert!(capture.next().is_none());
    capture.helper.join().expect("it ends").expect("it is good");
}

#[test]
fn it_ends_by_itself() {
    let start_of = Instant::now();
    let capture = start(1);
    capture.hears(&announcement(SENSOR));
    let (packets, _, late) = capture.rest();
    assert!(late && packets.len() == 1);
    let time = start_of.elapsed();
    assert!((1..10).contains(&time.as_secs()), "{time:?}");
}

#[test]
fn it_never_outlives_the_daemon() {
    let capture = start(3600);
    drop(capture.daemon);
    let start = Instant::now();
    // It fails or not, but it ends.
    let _ = capture.helper.join().expect("it does not panic");
    assert!(start.elapsed() < Duration::from_secs(10));

    // Nor does it start if the first thing is not what it expects.
    let (daemon, own) = pair(SocketType::SEQPACKET);
    send(&daemon, &Order::Stop.encode(), SendFlags::empty()).expect("it is there");
    let open = || -> io::Result<OwnedFd> { panic!("nothing must be opened") };
    assert!(serve(&own, open).is_err());
}

#[test]
fn the_error_of_the_kernel_arrives() {
    let (daemon, own) = pair(SocketType::SEQPACKET);
    let address = SENSOR;
    let order = Order::Start {
        address,
        seconds: 1,
    };
    send(&daemon, &order.encode(), SendFlags::empty()).expect("it is there");
    serve(&own, || Err(io::Error::from_raw_os_error(1))).expect("it said it");
    let mut message = [0; 16];
    let (length, _) = recv(&daemon, &mut message[..], RecvFlags::empty()).expect("it answers");
    let reply = Reply::decode(&message[..length]);
    assert_eq!(reply, Some(Reply::Failed { errno: 1 }));
}

/// The kernel counts what it discards in the same place for every socket. Those of UDP
/// can discard here, unlike the ones of the other tests.
#[test]
fn what_the_kernel_discards_is_counted() {
    let monitor = UdpSocket::bind("127.0.0.1:0").expect("it opens");
    let to = monitor.local_addr().expect("it has one");
    let kernel = UdpSocket::bind("127.0.0.1:0").expect("it opens");
    rustix::net::sockopt::set_socket_recv_buffer_size(&monitor, 2304).expect("it is valid");
    // Before anybody reads.
    const SENT: u64 = 500;
    for _ in 0..SENT {
        kernel.send_to(&announcement(SENSOR), to).expect("sent");
    }
    let (daemon, own) = pair(SocketType::SEQPACKET);
    let helper = thread::spawn(move || serve(&own, || Ok(monitor.into())));
    let capture = Capture {
        daemon,
        kernel: kernel.into(),
        helper,
    };
    let address = SENSOR;
    capture.say(Order::Start {
        address,
        seconds: 1,
    });
    assert_eq!(capture.next(), Some(Reply::Started));
    let (packets, counts, _) = capture.rest();
    assert!(counts.lost > 0);
    assert_eq!(packets.len() as u64 + counts.lost, SENT);
}

/// Without systemd, the program makes the socket itself.
#[test]
fn only_its_user_and_group_can_ask_for_a_capture() {
    let directory = std::env::temp_dir().join(format!("ble-capture-{}", std::process::id()));
    fs::create_dir(&directory).expect("it is new");
    let path = directory.join("socket");
    // The second time it replaces what the previous run left.
    for _ in 0..2 {
        let socket_of_helper = listen(&path).expect("it listens");
        let mode = fs::metadata(&path).expect("it exists").permissions().mode();
        assert_eq!(mode & 0o777, 0o660);
        let daemon = socket(AddressFamily::UNIX, SocketType::SEQPACKET, None).expect("it opens");
        let address = SocketAddrUnix::new(&path).expect("it is short");
        connect(&daemon, &address).expect("somebody listens");
        let own = accept(&socket_of_helper).expect("it is there");
        drop(daemon);
        assert!(serve(&own, || unreachable!("nobody asked for a capture")).is_err());
    }
    fs::remove_file(&path).expect("it exists");
    fs::write(&path, "of somebody else").expect("it is written");
    assert!(listen(&path).is_err());
    assert_eq!(
        fs::read(&path).expect("it is still there"),
        b"of somebody else"
    );
    fs::remove_dir_all(&directory).expect("it exists");
}
