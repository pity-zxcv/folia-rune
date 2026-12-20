//! In-memory websocket fan-out for Folia jam rooms.
//!
//! The relay intentionally keeps no account, credential, media, or persistent room database. Rooms
//! live only in process memory; an empty room is retained briefly so a disconnected member can rejoin.

use std::collections::HashMap;
use std::io;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use folia_jam::{
    ClientFrame, JamMember, JamState, JamTick, MAX_FRAME_BYTES, MAX_MEMBERS, ServerFrame, Stamped, normalize_code,
    random_token, unix_ms, validate_state, validate_tick,
};
use futures_util::{SinkExt, StreamExt};
use tokio::net::TcpListener;
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;

const GRACE: Duration = Duration::from_secs(5 * 60);
const RATE_BURST: f64 = 20.0;
const RATE_PER_SECOND: f64 = 5.0;
const MAX_NAME_CHARS: usize = 32;

type Sender = mpsc::UnboundedSender<Message>;

#[derive(Default)]
pub struct Hub {
    rooms: Mutex<HashMap<String, Arc<Mutex<Room>>>>,
}

/// Runs the relay until the process is stopped. TLS is expected to be terminated by the reverse
/// proxy in front of this process when it is exposed as `wss://`.
pub async fn serve(address: SocketAddr) -> io::Result<()> {
    let listener = TcpListener::bind(address).await?;
    tracing::info!(%address, "folia jam relay listening");
    let hub = Arc::new(Hub::default());
    loop {
        let (stream, peer) = listener.accept().await?;
        let hub = Arc::clone(&hub);
        tokio::spawn(async move {
            if let Err(error) = socket(stream, hub).await {
                tracing::debug!(%peer, error = %error, "jam socket ended with an error");
            }
        });
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JoinRequest {
    pub code: String,
    pub create: bool,
    pub name: String,
}

pub fn parse_join_request(uri: &str) -> Result<JoinRequest, &'static str> {
    let url = url::Url::parse(&format!("ws://relay{uri}")).map_err(|_| "bad request path")?;
    let code = url.path().strip_prefix("/jam/").and_then(normalize_code).ok_or("bad room code")?;
    let mut create = None;
    let mut version = None;
    let mut name = String::new();
    for (key, value) in url.query_pairs() {
        match key.as_ref() {
            "create" => create = Some(value.into_owned()),
            "name" => name = value.into_owned(),
            "v" => version = Some(value.into_owned()),
            _ => {}
        }
    }
    let create = match create.as_deref() {
        Some("1") => true,
        Some("0") => false,
        _ => return Err("expected create=0 or create=1"),
    };
    if version.as_deref() != Some(folia_jam::PROTOCOL_VERSION) {
        return Err("unsupported protocol version");
    }
    Ok(JoinRequest { code, create, name: clean_name(&name) })
}

fn clean_name(raw: &str) -> String {
    let stripped: String = raw.chars().filter(|ch| !ch.is_control()).collect();
    let trimmed: String = stripped.trim().chars().take(MAX_NAME_CHARS).collect();
    if trimmed.trim_end().is_empty() { "Guest".into() } else { trimmed }
}

struct Member {
    id: String,
    name: String,
    tx: Sender,
}

impl Member {
    fn public(&self) -> JamMember {
        JamMember { id: self.id.clone(), name: self.name.clone() }
    }
}

struct Room {
    code: String,
    host: String,
    control: bool,
    queue: bool,
    members: Vec<Member>,
    state: Option<Stamped<JamState>>,
    tick: Option<Stamped<JamTick>>,
    empty_since: Option<Instant>,
    empty_epoch: u64,
}

impl Room {
    fn new(code: String) -> Self {
        Self {
            code,
            host: String::new(),
            control: false,
            queue: true,
            members: Vec::new(),
            state: None,
            tick: None,
            empty_since: None,
            empty_epoch: 0,
        }
    }

    fn lock(room: &Arc<Mutex<Room>>) -> MutexGuard<'_, Room> {
        room.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn reset(&mut self) {
        let code = self.code.clone();
        let empty_epoch = self.empty_epoch;
        *self = Self::new(code);
        self.empty_epoch = empty_epoch;
    }

    fn members_json(&self) -> Vec<JamMember> {
        self.members.iter().map(Member::public).collect()
    }

    fn send(member: &Member, frame: &ServerFrame) {
        if let Ok(text) = serde_json::to_string(frame) {
            let _ = member.tx.send(Message::text(text));
        }
    }

    fn broadcast(&self, frame: &ServerFrame, skip: Option<&str>) {
        for member in &self.members {
            if skip != Some(member.id.as_str()) {
                Self::send(member, frame);
            }
        }
    }
}

pub(crate) enum JoinOutcome {
    Accepted { room: Arc<Mutex<Room>>, member_id: String },
    Rejected { code: &'static str, message: &'static str },
}

impl Hub {
    fn rooms(&self) -> MutexGuard<'_, HashMap<String, Arc<Mutex<Room>>>> {
        self.rooms.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub(crate) fn join(&self, request: JoinRequest, tx: Sender) -> JoinOutcome {
        loop {
            let mut rooms = self.rooms();
            let room_arc = match rooms.get(&request.code) {
                Some(room) => Arc::clone(room),
                None if request.create => {
                    let room = Arc::new(Mutex::new(Room::new(request.code.clone())));
                    rooms.insert(request.code.clone(), Arc::clone(&room));
                    room
                }
                None => return JoinOutcome::Rejected { code: "not_found", message: "no such room" },
            };

            let mut room = Room::lock(&room_arc);
            let expired_empty =
                room.members.is_empty() && room.empty_since.is_some_and(|since| since.elapsed() >= GRACE);
            if expired_empty {
                rooms.remove(&request.code);
                if !request.create {
                    return JoinOutcome::Rejected { code: "not_found", message: "no such room" };
                }
                continue;
            }

            if request.create {
                if !room.members.is_empty() {
                    return JoinOutcome::Rejected { code: "taken", message: "that room code is in use" };
                }
                room.reset();
            } else if room.members.len() >= MAX_MEMBERS {
                return JoinOutcome::Rejected { code: "full", message: "the room is full" };
            }

            let was_empty = room.members.is_empty();
            let id = random_token(8);
            room.members.push(Member { id: id.clone(), name: request.name.clone(), tx: tx.clone() });
            if was_empty {
                room.host = id.clone();
            }
            room.empty_since = None;
            let welcome = ServerFrame::Welcome {
                you: id.clone(),
                host: room.host.clone(),
                control: room.control,
                queue: room.queue,
                members: room.members_json(),
                now: unix_ms(),
                state: room.state.clone(),
                tick: room.tick.clone(),
            };
            let update = ServerFrame::Members { host: room.host.clone(), members: room.members_json() };
            if let Some(me) = room.members.iter().find(|member| member.id == id) {
                Room::send(me, &welcome);
            }
            room.broadcast(&update, Some(&id));
            return JoinOutcome::Accepted { room: Arc::clone(&room_arc), member_id: id };
        }
    }
}

fn send_frame(tx: &Sender, frame: &ServerFrame) {
    if let Ok(text) = serde_json::to_string(frame) {
        let _ = tx.send(Message::text(text));
    }
}

fn send_error(tx: &Sender, code: &str, message: &str) {
    send_frame(tx, &ServerFrame::Error { code: code.into(), msg: Some(message.into()) });
}

async fn socket(stream: tokio::net::TcpStream, hub: Arc<Hub>) -> Result<(), String> {
    let seen_uri = Arc::new(Mutex::new(None::<String>));
    let capture = Arc::clone(&seen_uri);
    let socket = tokio_tungstenite::accept_hdr_async(
        stream,
        move |request: &tokio_tungstenite::tungstenite::handshake::server::Request, response| {
            if let Ok(mut slot) = capture.lock() {
                *slot = Some(request.uri().to_string());
            }
            Ok(response)
        },
    )
    .await
    .map_err(|error| error.to_string())?;
    let uri = seen_uri.lock().ok().and_then(|slot| slot.clone()).unwrap_or_default();
    let (out_tx, mut out_rx) = mpsc::unbounded_channel();
    let (mut write, mut read) = socket.split();
    let writer = tokio::spawn(async move {
        while let Some(message) = out_rx.recv().await {
            if write.send(message).await.is_err() {
                break;
            }
        }
    });

    let result = async {
        let request = match parse_join_request(&uri) {
            Ok(request) => request,
            Err(message) => {
                send_error(&out_tx, "bad", message);
                let _ = out_tx.send(Message::Close(None));
                return Ok(());
            }
        };
        let (room, member_id) = match hub.join(request, out_tx.clone()) {
            JoinOutcome::Accepted { room, member_id } => (room, member_id),
            JoinOutcome::Rejected { code, message } => {
                send_error(&out_tx, code, message);
                let _ = out_tx.send(Message::Close(None));
                return Ok(());
            }
        };

        let mut bucket = Bucket::default();
        while let Some(incoming) = read.next().await {
            let message = match incoming {
                Ok(message) => message,
                Err(_) => break,
            };
            if matches!(message, Message::Close(_)) {
                break;
            }
            let Message::Text(text) = message else {
                send_error(&out_tx, "bad", "binary frames are not supported");
                continue;
            };
            if text.len() > MAX_FRAME_BYTES {
                send_error(&out_tx, "bad", "frame too large");
                continue;
            }
            if !bucket.allow() {
                send_error(&out_tx, "rate", "slow down");
                continue;
            }
            let frame = match serde_json::from_str::<ClientFrame>(&text) {
                Ok(frame) => frame,
                Err(_) => {
                    send_error(&out_tx, "bad", "expected a protocol JSON object");
                    continue;
                }
            };
            if process_frame(&hub, &room, &member_id, frame) {
                break;
            }
        }
        leave(&hub, &room, &member_id);
        Ok(())
    }
    .await;
    writer.abort();
    result
}

struct Bucket {
    tokens: f64,
    last: Instant,
}

impl Default for Bucket {
    fn default() -> Self {
        Self { tokens: RATE_BURST, last: Instant::now() }
    }
}

impl Bucket {
    fn allow(&mut self) -> bool {
        let now = Instant::now();
        self.tokens = (self.tokens + now.duration_since(self.last).as_secs_f64() * RATE_PER_SECOND).min(RATE_BURST);
        self.last = now;
        if self.tokens < 1.0 {
            return false;
        }
        self.tokens -= 1.0;
        true
    }
}

/// Processes one already parsed client frame. Returns true when this connection is leaving.
fn process_frame(hub: &Arc<Hub>, room: &Arc<Mutex<Room>>, member_id: &str, frame: ClientFrame) -> bool {
    if matches!(frame, ClientFrame::Bye) {
        return true;
    }
    if matches!(frame, ClientFrame::End) {
        let is_host = Room::lock(room).host == member_id;
        if is_host {
            end_room(hub, room);
        } else if let Some(member) = Room::lock(room).members.iter().find(|member| member.id == member_id) {
            Room::send(
                member,
                &ServerFrame::Error { code: "denied".into(), msg: Some("only the host can end the room".into()) },
            );
        }
        return false;
    }

    let mut room = Room::lock(room);
    let Some(me_index) = room.members.iter().position(|member| member.id == member_id) else { return true };
    let is_host = room.host == member_id;
    if matches!(frame, ClientFrame::State { .. } | ClientFrame::Tick { .. } | ClientFrame::Control { .. }) && !is_host {
        let member = &room.members[me_index];
        Room::send(
            member,
            &ServerFrame::Error { code: "denied".into(), msg: Some("only the host can publish playback".into()) },
        );
        return false;
    }

    match frame {
        ClientFrame::Ping { c } => {
            let now = unix_ms();
            let member = &room.members[me_index];
            Room::send(member, &ServerFrame::Pong { c, t2: now, t3: unix_ms() });
        }
        ClientFrame::State { state } => {
            if !validate_state(&state) {
                let member = &room.members[me_index];
                Room::send(member, &ServerFrame::Error { code: "bad".into(), msg: Some("malformed state".into()) });
                return false;
            }
            let stamped = Stamped { value: state, ts: unix_ms() };
            room.state = Some(stamped.clone());
            room.tick = Some(Stamped {
                value: JamTick {
                    current_key: stamped.value.current_key.clone(),
                    position_ms: stamped.value.position_ms,
                    at_server_ms: stamped.value.at_server_ms,
                    playing: stamped.value.playing,
                    speed: stamped.value.speed,
                    revision: stamped.value.revision,
                },
                ts: stamped.ts,
            });
            room.broadcast(&ServerFrame::State { state: stamped.value, ts: stamped.ts }, Some(member_id));
        }
        ClientFrame::Tick { tick } => {
            if !validate_tick(&tick) {
                let member = &room.members[me_index];
                Room::send(member, &ServerFrame::Error { code: "bad".into(), msg: Some("malformed tick".into()) });
                return false;
            }
            let ts = unix_ms();
            room.tick = Some(Stamped { value: tick.clone(), ts });
            room.broadcast(&ServerFrame::Tick { tick, ts }, Some(member_id));
        }
        ClientFrame::Control { control, queue } => {
            room.control = control;
            room.queue = queue;
            room.broadcast(&ServerFrame::Control { control, queue }, None);
        }
        ClientFrame::Req { cmd } => {
            if !cmd.valid() {
                let member = &room.members[me_index];
                Room::send(member, &ServerFrame::Error { code: "bad".into(), msg: Some("malformed request".into()) });
                return false;
            }
            if cmd.is_playback_control() && !room.control && !is_host {
                let member = &room.members[me_index];
                Room::send(
                    member,
                    &ServerFrame::Error {
                        code: "denied".into(),
                        msg: Some("the host has not enabled guest playback control".into()),
                    },
                );
                return false;
            }
            if !cmd.is_playback_control() && !room.queue && !is_host {
                let member = &room.members[me_index];
                Room::send(
                    member,
                    &ServerFrame::Error {
                        code: "denied".into(),
                        msg: Some("the host has not enabled adding songs".into()),
                    },
                );
                return false;
            }
            let from = room.members[me_index].id.clone();
            let name = room.members[me_index].name.clone();
            if let Some(host) = room.members.iter().find(|member| member.id == room.host) {
                Room::send(host, &ServerFrame::Req { from, name, cmd });
            }
        }
        ClientFrame::Bye | ClientFrame::End => {}
    }
    false
}

fn end_room(hub: &Arc<Hub>, room: &Arc<Mutex<Room>>) {
    let members = {
        let mut rooms = hub.rooms();
        let mut locked = Room::lock(room);
        let members = std::mem::take(&mut locked.members);
        if rooms.get(&locked.code).is_some_and(|existing| Arc::ptr_eq(existing, room)) {
            rooms.remove(&locked.code);
        }
        members
    };
    for member in members {
        Room::send(&member, &ServerFrame::Ended);
        let _ = member.tx.send(Message::Close(None));
    }
}

fn cleanup_empty(hub: &Hub, code: &str, room: &Arc<Mutex<Room>>, empty_epoch: u64) {
    let mut rooms = hub.rooms();
    if !rooms.get(code).is_some_and(|existing| Arc::ptr_eq(existing, room)) {
        return;
    }
    let room = Room::lock(room);
    if room.members.is_empty() && room.empty_since.is_some() && room.empty_epoch == empty_epoch {
        rooms.remove(code);
    }
}

fn leave(hub: &Arc<Hub>, room: &Arc<Mutex<Room>>, member_id: &str) {
    let room_arc = Arc::clone(room);
    let cleanup = {
        let mut room = Room::lock(room);
        let Some(position) = room.members.iter().position(|member| member.id == member_id) else { return };
        room.members.remove(position);
        if room.members.is_empty() {
            room.empty_since = Some(Instant::now());
            room.empty_epoch += 1;
            Some((room.code.clone(), Arc::clone(hub), room_arc, room.empty_epoch))
        } else {
            if room.host == member_id {
                room.host = room.members[0].id.clone();
            }
            let update = ServerFrame::Members { host: room.host.clone(), members: room.members_json() };
            room.broadcast(&update, None);
            None
        }
    };
    if let Some((code, hub, room, empty_epoch)) = cleanup {
        tokio::spawn(async move {
            tokio::time::sleep(GRACE).await;
            cleanup_empty(&hub, &code, &room, empty_epoch);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use folia_jam::{JamCommand, JamOnlineInfo, JamTrack, JamTrackSource};

    fn request(create: bool) -> JoinRequest {
        JoinRequest { code: "ABC234".into(), create, name: "Listener".into() }
    }

    fn track() -> JamTrack {
        JamTrack {
            key: "netease:42".into(),
            title: "Song".into(),
            artist: "Artist".into(),
            album: String::new(),
            duration_ms: 1000,
            source: JamTrackSource::Online {
                provider: "netease".into(),
                id: "42".into(),
                info: JamOnlineInfo::default(),
                cover_url: None,
            },
        }
    }

    fn state(key: &str) -> JamState {
        JamState {
            queue: vec![track()],
            index: 0,
            current_key: key.into(),
            position_ms: 100,
            at_server_ms: unix_ms(),
            playing: true,
            speed: 1.0,
            revision: 1,
        }
    }

    fn frame_json(message: Message) -> serde_json::Value {
        let Message::Text(text) = message else { return serde_json::Value::Null };
        serde_json::from_str(&text).unwrap_or(serde_json::Value::Null)
    }

    #[test]
    fn parses_join_requests() {
        let parsed = parse_join_request("/jam/abc-234?create=1&name=A+listener&v=1").unwrap();
        assert_eq!(parsed.code, "ABC234");
        assert!(parsed.create);
        assert_eq!(parsed.name, "A listener");
        assert!(parse_join_request("/jam/ABC234?create=0&v=1").is_ok());
        assert!(parse_join_request("/jam/ABC23O?create=0&v=1").is_err());
        assert!(parse_join_request("/jam/ABC234?create=0&v=2").is_err());
    }

    #[test]
    fn host_join_guest_join_and_member_broadcast() {
        let hub = Hub::default();
        let (host_tx, mut host_rx) = mpsc::unbounded_channel();
        let JoinOutcome::Accepted { room, member_id: host } = hub.join(request(true), host_tx) else {
            panic!("host should join");
        };
        assert_eq!(frame_json(host_rx.try_recv().unwrap())["t"], "welcome");

        let (guest_tx, mut guest_rx) = mpsc::unbounded_channel();
        let JoinOutcome::Accepted { member_id: guest, .. } = hub.join(request(false), guest_tx) else {
            panic!("guest should join");
        };
        assert_eq!(frame_json(guest_rx.try_recv().unwrap())["t"], "welcome");
        assert_eq!(frame_json(host_rx.try_recv().unwrap())["t"], "members");
        assert_eq!(Room::lock(&room).members.len(), 2);
        assert_ne!(host, guest);
    }

    #[test]
    fn only_host_publishes_state_and_guest_receives_it() {
        let hub = Arc::new(Hub::default());
        let (host_tx, mut host_rx) = mpsc::unbounded_channel();
        let (guest_tx, mut guest_rx) = mpsc::unbounded_channel();
        let JoinOutcome::Accepted { room, member_id: host } = hub.join(request(true), host_tx) else { panic!("host") };
        let JoinOutcome::Accepted { member_id: guest, .. } = hub.join(request(false), guest_tx) else {
            panic!("guest")
        };
        let _ = host_rx.try_recv();
        let _ = host_rx.try_recv();
        let _ = guest_rx.try_recv();

        process_frame(&hub, &room, &guest, ClientFrame::State { state: state("x") });
        let denied = frame_json(guest_rx.try_recv().unwrap());
        assert_eq!(denied["code"], "denied");

        process_frame(&hub, &room, &host, ClientFrame::State { state: state("x") });
        let forwarded = frame_json(guest_rx.try_recv().unwrap());
        assert_eq!(forwarded["t"], "state");
        assert_eq!(forwarded["state"]["current_key"], "x");
    }

    #[test]
    fn permission_model_gates_playback_control_and_adds() {
        let hub = Arc::new(Hub::default());
        let (host_tx, mut host_rx) = mpsc::unbounded_channel();
        let (guest_tx, mut guest_rx) = mpsc::unbounded_channel();
        let JoinOutcome::Accepted { room, member_id: host } = hub.join(request(true), host_tx) else { panic!("host") };
        let JoinOutcome::Accepted { member_id: guest, .. } = hub.join(request(false), guest_tx) else {
            panic!("guest")
        };
        let _ = host_rx.try_recv();
        let _ = host_rx.try_recv();
        let _ = guest_rx.try_recv();

        process_frame(&hub, &room, &guest, ClientFrame::Req { cmd: JamCommand::Toggle });
        assert_eq!(frame_json(guest_rx.try_recv().unwrap())["code"], "denied");
        process_frame(&hub, &room, &guest, ClientFrame::Req { cmd: JamCommand::Add { track: track() } });
        let forwarded = frame_json(host_rx.try_recv().unwrap());
        assert_eq!(forwarded["t"], "req");

        process_frame(&hub, &room, &host, ClientFrame::Control { control: true, queue: false });
        let _ = host_rx.try_recv();
        let _ = guest_rx.try_recv();
        process_frame(&hub, &room, &guest, ClientFrame::Req { cmd: JamCommand::Toggle });
        assert_eq!(frame_json(host_rx.try_recv().unwrap())["t"], "req");
        process_frame(&hub, &room, &guest, ClientFrame::Req { cmd: JamCommand::Add { track: track() } });
        assert_eq!(frame_json(guest_rx.try_recv().unwrap())["code"], "denied");
    }

    #[test]
    fn earliest_guest_becomes_host_when_host_leaves() {
        let hub = Arc::new(Hub::default());
        let (host_tx, mut host_rx) = mpsc::unbounded_channel();
        let (guest_tx, mut guest_rx) = mpsc::unbounded_channel();
        let JoinOutcome::Accepted { room, member_id: host } = hub.join(request(true), host_tx) else { panic!("host") };
        let JoinOutcome::Accepted { member_id: guest, .. } = hub.join(request(false), guest_tx) else {
            panic!("guest")
        };
        let _ = host_rx.try_recv();
        let _ = host_rx.try_recv();
        let _ = guest_rx.try_recv();
        leave(&hub, &room, &host);
        let update = frame_json(guest_rx.try_recv().unwrap());
        assert_eq!(update["t"], "members");
        assert_eq!(update["host"], guest);
    }

    #[test]
    fn concurrent_create_collision_has_one_host_and_one_rejection() {
        use std::sync::Barrier;

        let hub = Arc::new(Hub::default());
        let barrier = Arc::new(Barrier::new(2));
        let mut handles = Vec::new();
        for _ in 0..2 {
            let hub = Arc::clone(&hub);
            let barrier = Arc::clone(&barrier);
            handles.push(std::thread::spawn(move || {
                barrier.wait();
                let (tx, _rx) = mpsc::unbounded_channel();
                hub.join(request(true), tx)
            }));
        }

        let mut accepted = Vec::new();
        let mut taken = 0;
        for handle in handles {
            match handle.join() {
                Ok(JoinOutcome::Accepted { room, member_id }) => accepted.push((room, member_id)),
                Ok(JoinOutcome::Rejected { code, .. }) => {
                    assert_eq!(code, "taken");
                    taken += 1;
                }
                Err(_) => panic!("join thread panicked"),
            }
        }
        assert_eq!(accepted.len(), 1);
        assert_eq!(taken, 1);
        assert_eq!(Room::lock(&accepted[0].0).members.len(), 1);
        assert_eq!(hub.rooms().len(), 1);
    }

    #[tokio::test(flavor = "current_thread")]
    async fn stale_cleanup_preserves_rejoined_and_replacement_rooms() {
        let hub = Arc::new(Hub::default());
        let (first_tx, _first_rx) = mpsc::unbounded_channel();
        let JoinOutcome::Accepted { room, member_id: first } = hub.join(request(true), first_tx) else {
            panic!("first host should join")
        };
        leave(&hub, &room, &first);
        let first_epoch = Room::lock(&room).empty_epoch;
        assert!(first_epoch > 0);

        let (rejoin_tx, _rejoin_rx) = mpsc::unbounded_channel();
        let JoinOutcome::Accepted { room: rejoined, member_id: rejoined_id } = hub.join(request(false), rejoin_tx)
        else {
            panic!("rejoin within grace should succeed")
        };
        assert!(Arc::ptr_eq(&room, &rejoined));
        cleanup_empty(&hub, "ABC234", &room, first_epoch);
        assert!(hub.rooms().get("ABC234").is_some_and(|existing| Arc::ptr_eq(existing, &room)));

        leave(&hub, &room, &rejoined_id);
        let second_epoch = Room::lock(&room).empty_epoch;
        assert!(second_epoch > first_epoch);
        cleanup_empty(&hub, "ABC234", &room, first_epoch);
        assert!(hub.rooms().contains_key("ABC234"));
        cleanup_empty(&hub, "ABC234", &room, second_epoch);
        assert!(!hub.rooms().contains_key("ABC234"));

        let (replacement_tx, _replacement_rx) = mpsc::unbounded_channel();
        let JoinOutcome::Accepted { room: replacement, member_id: replacement_id } =
            hub.join(request(true), replacement_tx)
        else {
            panic!("replacement host should join")
        };
        assert!(!Arc::ptr_eq(&room, &replacement));
        leave(&hub, &replacement, &replacement_id);
        cleanup_empty(&hub, "ABC234", &room, first_epoch);
        assert!(hub.rooms().get("ABC234").is_some_and(|existing| Arc::ptr_eq(existing, &replacement)));
    }

    #[test]
    fn rate_bucket_refills() {
        let mut bucket = Bucket::default();
        for _ in 0..20 {
            assert!(bucket.allow());
        }
        assert!(!bucket.allow());
    }
}
