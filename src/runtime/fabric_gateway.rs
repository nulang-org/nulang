//! Loopback-only NATS core protocol gateway for Nulang Fabric.
//!
//! Nothing listens until [`Runtime::fabric_gateway_start`] is called. The
//! gateway has no threads of its own: the host calls
//! [`Runtime::fabric_gateway_poll`] from the thread that owns the runtime.
//!
//! Clients talk to each other and to the host program. The host names the
//! subjects it wants with [`Runtime::fabric_gateway_listen`], drains them with
//! [`Runtime::fabric_gateway_take`] and answers with
//! [`Runtime::fabric_publish_bytes`].
//!
//! Client messages are deliberately not delivered to actors. The runtime keeps
//! every heap value an actor receives until the actor exits, so a network
//! client could grow an actor's heap without limit.
//!
//! Supported: `CONNECT`, `PING`, `PONG`, `PUB`, `SUB` (with queue groups) and
//! `UNSUB` (with a maximum). Not supported: headers, authentication, TLS,
//! clustering and JetStream. There is no authentication, so any process on the
//! machine can connect; this is why non-loopback addresses are refused.

use std::collections::{BTreeMap, HashMap};
use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};

use super::distributed_context::{validate_pattern, validate_topic, PatternTrie};
use super::Runtime;

const MAX_CONNECTIONS: usize = 64;
const MAX_SUBSCRIPTIONS_PER_CONNECTION: usize = 1024;
const MAX_CONTROL_LINE: usize = 4096;
const MAX_PAYLOAD: usize = 1024 * 1024;
/// A client that stops reading is disconnected once this much is queued.
const MAX_PENDING_OUTPUT: usize = 8 * 1024 * 1024;
/// Bytes read from one connection per poll, so no client starves the others.
const READ_BUDGET: usize = 64 * 1024;
const MAX_QUEUE_CURSORS: usize = 1024;
/// Bytes of client publications held for the host before new ones are dropped.
const MAX_HOST_BACKLOG: usize = 8 * 1024 * 1024;

/// A client publication on a subject the host listens to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FabricGatewayMessage {
    pub subject: String,
    pub reply: Option<String>,
    pub payload: Vec<u8>,
}

impl FabricGatewayMessage {
    fn size(&self) -> usize {
        std::mem::size_of::<Self>()
            + self.subject.len()
            + self.reply.as_ref().map_or(0, String::len)
            + self.payload.len()
    }
}

enum Command {
    Connect {
        verbose: bool,
        echo: bool,
    },
    Ping,
    Pong,
    Sub {
        pattern: String,
        queue: Option<String>,
        sid: String,
    },
    Unsub {
        sid: String,
        max: Option<u64>,
    },
    Pub(FabricGatewayMessage),
    Fatal(&'static str),
}

struct Connection {
    stream: TcpStream,
    input: Vec<u8>,
    output: Vec<u8>,
    /// A `PUB` control line whose payload has not fully arrived.
    pending: Option<(String, Option<String>, usize)>,
    subscriptions: usize,
    verbose: bool,
    echo: bool,
    closing: bool,
}

impl Connection {
    fn queue(&mut self, bytes: &[u8]) {
        if self.closing {
            return;
        }
        if self.output.len() + bytes.len() > MAX_PENDING_OUTPUT {
            // A partial frame would corrupt the stream, so drop everything.
            self.output.clear();
            self.closing = true;
            return;
        }
        self.output.extend_from_slice(bytes);
    }

    fn ok(&mut self) {
        if self.verbose {
            self.queue(b"+OK\r\n");
        }
    }

    fn error(&mut self, message: &str) {
        self.queue(format!("-ERR '{message}'\r\n").as_bytes());
    }

    /// Read what is available. Returns false once the peer has closed.
    fn fill(&mut self) -> bool {
        let mut chunk = [0u8; 8192];
        let mut taken = 0;
        while taken < READ_BUDGET {
            match self.stream.read(&mut chunk) {
                Ok(0) => return false,
                Ok(n) => {
                    self.input.extend_from_slice(&chunk[..n]);
                    taken += n;
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(_) => return false,
            }
        }
        true
    }

    fn flush(&mut self) -> bool {
        let mut written = 0;
        let mut alive = true;
        while written < self.output.len() {
            match self.stream.write(&self.output[written..]) {
                Ok(0) => {
                    alive = false;
                    break;
                }
                Ok(n) => written += n,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(_) => {
                    alive = false;
                    break;
                }
            }
        }
        self.output.drain(..written);
        alive
    }

    /// Split the buffered input into complete commands.
    fn parse(&mut self) -> Vec<Command> {
        let mut commands = Vec::new();
        let mut start = 0;
        loop {
            let rest = &self.input[start..];
            if let Some((_, _, length)) = self.pending {
                if rest.len() < length + 2 {
                    break;
                }
                if &rest[length..length + 2] != b"\r\n" {
                    commands.push(Command::Fatal("Unknown Protocol Operation"));
                    break;
                }
                let (subject, reply, _) = self.pending.take().expect("pending publish");
                commands.push(Command::Pub(FabricGatewayMessage {
                    subject,
                    reply,
                    payload: rest[..length].to_vec(),
                }));
                start += length + 2;
                continue;
            }
            let Some(newline) = rest.iter().position(|&byte| byte == b'\n') else {
                if rest.len() > MAX_CONTROL_LINE {
                    commands.push(Command::Fatal("Maximum Control Line Exceeded"));
                }
                break;
            };
            if newline > MAX_CONTROL_LINE {
                commands.push(Command::Fatal("Maximum Control Line Exceeded"));
                break;
            }
            let parsed = std::str::from_utf8(&rest[..newline])
                .map_err(|_| "Unknown Protocol Operation")
                .and_then(|line| parse_line(line.trim_end_matches('\r')));
            start += newline + 1;
            match parsed {
                Ok(Line::Command(command)) => commands.push(command),
                Ok(Line::Publish(subject, reply, length)) => {
                    self.pending = Some((subject, reply, length));
                }
                Ok(Line::Empty) => {}
                // Stop at the first bad line. A browser talking HTTP to this
                // port must not get its request body read as commands.
                Err(message) => {
                    commands.push(Command::Fatal(message));
                    break;
                }
            }
        }
        self.input.drain(..start);
        commands
    }
}

enum Line {
    Empty,
    Command(Command),
    Publish(String, Option<String>, usize),
}

fn parse_line(line: &str) -> Result<Line, &'static str> {
    const UNKNOWN: &str = "Unknown Protocol Operation";
    let line = line.trim_start();
    if line.is_empty() {
        return Ok(Line::Empty);
    }
    let (operation, rest) = line.split_once([' ', '\t']).unwrap_or((line, ""));
    let fields: Vec<&str> = rest.split_ascii_whitespace().collect();
    let command = match operation.to_ascii_uppercase().as_str() {
        "PING" => Command::Ping,
        "PONG" => Command::Pong,
        "CONNECT" => {
            let options: serde_json::Value = serde_json::from_str(rest).map_err(|_| UNKNOWN)?;
            let flag = |name: &str, default| {
                options
                    .get(name)
                    .and_then(serde_json::Value::as_bool)
                    .unwrap_or(default)
            };
            Command::Connect {
                verbose: flag("verbose", false),
                echo: flag("echo", true),
            }
        }
        "SUB" => match fields[..] {
            [pattern, sid] => Command::Sub {
                pattern: pattern.to_string(),
                queue: None,
                sid: sid.to_string(),
            },
            [pattern, queue, sid] => Command::Sub {
                pattern: pattern.to_string(),
                queue: Some(queue.to_string()),
                sid: sid.to_string(),
            },
            _ => return Err(UNKNOWN),
        },
        "UNSUB" => match fields[..] {
            [sid] => Command::Unsub {
                sid: sid.to_string(),
                max: None,
            },
            [sid, max] => Command::Unsub {
                sid: sid.to_string(),
                max: Some(max.parse().map_err(|_| UNKNOWN)?),
            },
            _ => return Err(UNKNOWN),
        },
        "PUB" => {
            let (subject, reply, length) = match fields[..] {
                [subject, length] => (subject, None, length),
                [subject, reply, length] => (subject, Some(reply.to_string()), length),
                _ => return Err(UNKNOWN),
            };
            let length: usize = length.parse().map_err(|_| UNKNOWN)?;
            if length > MAX_PAYLOAD {
                return Err("Maximum Payload Violation");
            }
            return Ok(Line::Publish(subject.to_string(), reply, length));
        }
        _ => return Err(UNKNOWN),
    };
    Ok(Line::Command(command))
}

struct Subscription {
    connection: u64,
    sid: String,
    pattern: String,
    queue: Option<String>,
    max: Option<u64>,
    delivered: u64,
}

/// Client subscriptions, indexed by the same token trie as actor wildcards.
#[derive(Default)]
struct Subscriptions {
    entries: Vec<Subscription>,
    trie: PatternTrie,
    /// Positions moved since the trie was built.
    stale: bool,
    queue_cursors: HashMap<String, usize>,
}

impl Subscriptions {
    fn add(&mut self, subscription: Subscription) {
        if !self.stale {
            self.trie.insert(&subscription.pattern, self.entries.len());
        }
        self.entries.push(subscription);
    }

    fn retain(&mut self, keep: impl FnMut(&Subscription) -> bool) {
        let before = self.entries.len();
        self.entries.retain(keep);
        self.stale |= before != self.entries.len();
    }

    fn matching(&mut self, subject: &str) -> Vec<usize> {
        if self.stale {
            self.trie = PatternTrie::default();
            for (position, entry) in self.entries.iter().enumerate() {
                self.trie.insert(&entry.pattern, position);
            }
            self.stale = false;
        }
        self.trie.matches(subject)
    }
}

pub(crate) struct FabricGateway {
    listener: TcpListener,
    address: SocketAddr,
    connections: BTreeMap<u64, Connection>,
    next_connection: u64,
    subscriptions: Subscriptions,
    /// Subjects the host wants, the matching messages not yet taken, and how
    /// many were dropped because the host fell behind.
    listens: PatternTrie,
    listen_count: usize,
    backlog: Vec<FabricGatewayMessage>,
    backlog_bytes: usize,
    dropped: u64,
}

impl FabricGateway {
    fn bind(address: SocketAddr) -> io::Result<Self> {
        if !address.ip().is_loopback() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "the Fabric gateway has no authentication and only binds loopback addresses",
            ));
        }
        let listener = TcpListener::bind(address)?;
        listener.set_nonblocking(true)?;
        Ok(Self {
            address: listener.local_addr()?,
            listener,
            connections: BTreeMap::new(),
            next_connection: 1,
            subscriptions: Subscriptions::default(),
            listens: PatternTrie::default(),
            listen_count: 0,
            backlog: Vec::new(),
            backlog_bytes: 0,
            dropped: 0,
        })
    }

    fn accept(&mut self) -> io::Result<usize> {
        let mut accepted = 0;
        loop {
            let stream = match self.listener.accept() {
                Ok((stream, _)) => stream,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => return Ok(accepted),
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) if e.kind() == io::ErrorKind::ConnectionAborted => continue,
                Err(e) => return Err(e),
            };
            accepted += 1;
            if stream.set_nonblocking(true).is_err() {
                continue;
            }
            let _ = stream.set_nodelay(true);
            let id = self.next_connection;
            self.next_connection += 1;
            let mut connection = Connection {
                stream,
                input: Vec::new(),
                output: Vec::new(),
                pending: None,
                subscriptions: 0,
                verbose: false,
                echo: true,
                closing: false,
            };
            if self.connections.len() >= MAX_CONNECTIONS {
                connection.error("maximum connections exceeded");
                connection.flush();
                continue;
            }
            let info = serde_json::json!({
                "server_id": "nulang-fabric",
                "server_name": "nulang-fabric",
                "version": env!("CARGO_PKG_VERSION"),
                "proto": 1,
                "host": self.address.ip().to_string(),
                "port": self.address.port(),
                "headers": false,
                "max_payload": MAX_PAYLOAD,
            });
            connection.queue(format!("INFO {info}\r\n").as_bytes());
            self.connections.insert(id, connection);
        }
    }

    /// Queue `payload` for every matching client subscription, one member per
    /// queue group. `origin` is the publishing connection, if any.
    fn deliver(
        &mut self,
        subject: &str,
        reply: Option<&str>,
        payload: &[u8],
        origin: Option<u64>,
    ) -> usize {
        let mut selected = Vec::new();
        let mut groups: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for position in self.subscriptions.matching(subject) {
            let entry = &self.subscriptions.entries[position];
            let Some(connection) = self.connections.get(&entry.connection) else {
                continue;
            };
            if connection.closing || (!connection.echo && origin == Some(entry.connection)) {
                continue;
            }
            match &entry.queue {
                Some(queue) => groups.entry(queue.clone()).or_default().push(position),
                None => selected.push(position),
            }
        }
        for (queue, members) in groups {
            let cursors = &mut self.subscriptions.queue_cursors;
            if cursors.len() >= MAX_QUEUE_CURSORS && !cursors.contains_key(&queue) {
                cursors.clear();
            }
            let cursor = cursors.entry(queue).or_insert(0);
            selected.push(members[*cursor % members.len()]);
            *cursor = cursor.wrapping_add(1);
        }

        let mut exhausted = false;
        let delivered = selected.len();
        for position in selected {
            let entry = &mut self.subscriptions.entries[position];
            entry.delivered += 1;
            exhausted |= entry.max.is_some_and(|max| entry.delivered >= max);
            let Some(connection) = self.connections.get_mut(&entry.connection) else {
                continue;
            };
            let header = match reply {
                Some(reply) => format!("MSG {subject} {} {reply} {}\r\n", entry.sid, payload.len()),
                None => format!("MSG {subject} {} {}\r\n", entry.sid, payload.len()),
            };
            connection.queue(header.as_bytes());
            connection.queue(payload);
            connection.queue(b"\r\n");
        }
        if exhausted {
            let connections = &mut self.connections;
            self.subscriptions.retain(|entry| {
                let done = entry.max.is_some_and(|max| entry.delivered >= max);
                if done {
                    if let Some(connection) = connections.get_mut(&entry.connection) {
                        connection.subscriptions -= 1;
                    }
                }
                !done
            });
        }
        delivered
    }

    fn hold_for_host(&mut self, message: FabricGatewayMessage) {
        if self.listens.matches(&message.subject).is_empty() {
            return;
        }
        if self.backlog_bytes + message.size() > MAX_HOST_BACKLOG {
            self.dropped += 1;
            return;
        }
        self.backlog_bytes += message.size();
        self.backlog.push(message);
    }

    fn apply(&mut self, id: u64, command: Command) {
        let Some(connection) = self.connections.get_mut(&id) else {
            return;
        };
        if connection.closing {
            return;
        }
        match command {
            Command::Connect { verbose, echo } => {
                connection.verbose = verbose;
                connection.echo = echo;
                connection.ok();
            }
            Command::Ping => connection.queue(b"PONG\r\n"),
            Command::Pong => {}
            Command::Sub {
                pattern,
                queue,
                sid,
            } => {
                if validate_pattern(&pattern).is_err() {
                    connection.error("Invalid Subject");
                } else if connection.subscriptions >= MAX_SUBSCRIPTIONS_PER_CONNECTION {
                    connection.error("maximum subscriptions exceeded");
                } else {
                    // Reusing a sid keeps the first subscription, as NATS does.
                    if !self
                        .subscriptions
                        .entries
                        .iter()
                        .any(|e| e.connection == id && e.sid == sid)
                    {
                        connection.subscriptions += 1;
                        self.subscriptions.add(Subscription {
                            connection: id,
                            sid,
                            pattern,
                            queue,
                            max: None,
                            delivered: 0,
                        });
                    }
                    connection.ok();
                }
            }
            Command::Unsub { sid, max } => {
                let mut removed = 0;
                if let Some(max) = max {
                    for entry in &mut self.subscriptions.entries {
                        if entry.connection == id && entry.sid == sid {
                            entry.max = Some(max);
                        }
                    }
                }
                self.subscriptions.retain(|entry| {
                    let done = entry.connection == id
                        && entry.sid == sid
                        && max.is_none_or(|max| entry.delivered >= max);
                    removed += usize::from(done);
                    !done
                });
                connection.subscriptions -= removed;
                connection.ok();
            }
            Command::Pub(message) => {
                let reply_ok = message
                    .reply
                    .as_deref()
                    .is_none_or(|reply| validate_topic(reply).is_ok());
                if validate_topic(&message.subject).is_err() || !reply_ok {
                    connection.error("Invalid Subject");
                    return;
                }
                connection.ok();
                self.deliver(
                    &message.subject,
                    message.reply.as_deref(),
                    &message.payload,
                    Some(id),
                );
                self.hold_for_host(message);
            }
            Command::Fatal(message) => {
                connection.error(message);
                connection.closing = true;
            }
        }
    }

    fn flush(&mut self) {
        let mut closed = Vec::new();
        for (&id, connection) in &mut self.connections {
            if !connection.flush() || connection.closing {
                closed.push(id);
            }
        }
        for id in closed {
            self.connections.remove(&id);
            self.subscriptions.retain(|entry| entry.connection != id);
        }
    }

    /// Run one non-blocking round of socket I/O and return the work done.
    fn poll(&mut self) -> io::Result<usize> {
        let mut work = self.accept()?;
        let ids: Vec<u64> = self.connections.keys().copied().collect();
        for id in ids {
            let Some(connection) = self.connections.get_mut(&id) else {
                continue;
            };
            let open = connection.fill();
            let commands = connection.parse();
            work += commands.len();
            for command in commands {
                self.apply(id, command);
            }
            if !open {
                work += 1;
                if let Some(connection) = self.connections.get_mut(&id) {
                    connection.closing = true;
                }
            }
        }
        self.flush();
        Ok(work)
    }
}

impl Runtime {
    /// Start the NATS-compatible gateway on a loopback address. Use port 0 to
    /// let the system choose; the bound address is returned.
    ///
    /// The gateway does nothing until [`Runtime::fabric_gateway_poll`] is
    /// called. It only serves this runtime shard.
    pub fn fabric_gateway_start(&mut self, address: SocketAddr) -> io::Result<SocketAddr> {
        if self.distributed.fabric_gateway.is_some() {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "the Fabric gateway is already running",
            ));
        }
        let gateway = FabricGateway::bind(address)?;
        let address = gateway.address;
        self.distributed.fabric_gateway = Some(gateway);
        Ok(address)
    }

    /// Close the listener and every client connection.
    pub fn fabric_gateway_stop(&mut self) {
        self.distributed.fabric_gateway = None;
    }

    /// Serve pending socket I/O without blocking.
    ///
    /// Returns the number of connections accepted or closed plus commands
    /// processed; a host loop can sleep briefly when it is zero.
    pub fn fabric_gateway_poll(&mut self) -> io::Result<usize> {
        match self.distributed.fabric_gateway.as_mut() {
            Some(gateway) => gateway.poll(),
            None => Ok(0),
        }
    }

    /// Ask for client publications matching `pattern` (NATS wildcards).
    pub fn fabric_gateway_listen(&mut self, pattern: &str) -> Result<(), String> {
        validate_pattern(pattern)?;
        let gateway = self
            .distributed
            .fabric_gateway
            .as_mut()
            .ok_or("the Fabric gateway is not running")?;
        gateway.listens.insert(pattern, gateway.listen_count);
        gateway.listen_count += 1;
        Ok(())
    }

    /// Take the client publications held for the host, oldest first. A message
    /// appears once however many patterns it matches.
    pub fn fabric_gateway_take(&mut self) -> Vec<FabricGatewayMessage> {
        let Some(gateway) = self.distributed.fabric_gateway.as_mut() else {
            return Vec::new();
        };
        gateway.backlog_bytes = 0;
        std::mem::take(&mut gateway.backlog)
    }

    /// Messages dropped because the host did not take them fast enough.
    pub fn fabric_gateway_dropped(&self) -> u64 {
        self.distributed
            .fabric_gateway
            .as_ref()
            .map_or(0, |gateway| gateway.dropped)
    }

    /// Publish bytes to gateway clients and return how many messages were
    /// queued for them. Actor subscriptions are not reached.
    pub fn fabric_publish_bytes(
        &mut self,
        subject: &str,
        reply: Option<&str>,
        payload: &[u8],
    ) -> Result<usize, String> {
        validate_topic(subject)?;
        if let Some(reply) = reply {
            validate_topic(reply)?;
        }
        if payload.len() > MAX_PAYLOAD {
            return Err("Fabric payload exceeds the gateway maximum".into());
        }
        let gateway = self
            .distributed
            .fabric_gateway
            .as_mut()
            .ok_or("the Fabric gateway is not running")?;
        let clients = gateway.deliver(subject, reply, payload, None);
        gateway.flush();
        Ok(clients)
    }
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader};
    use std::time::{Duration, Instant};

    use super::*;
    fn loopback() -> SocketAddr {
        "127.0.0.1:0".parse().unwrap()
    }

    struct Client(BufReader<TcpStream>);

    impl Client {
        fn connect(runtime: &mut Runtime, address: SocketAddr) -> Self {
            let stream = TcpStream::connect(address).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_millis(5)))
                .unwrap();
            let mut client = Client(BufReader::new(stream));
            assert!(client.line(runtime).starts_with("INFO {"));
            client
        }

        fn send(&mut self, bytes: &str) {
            self.0.get_mut().write_all(bytes.as_bytes()).unwrap();
        }

        /// Next line, polling the gateway until it arrives; empty at EOF.
        fn line(&mut self, runtime: &mut Runtime) -> String {
            let deadline = Instant::now() + Duration::from_secs(5);
            let mut line = String::new();
            loop {
                runtime.fabric_gateway_poll().unwrap();
                match self.0.read_line(&mut line) {
                    Ok(0) => return line,
                    Ok(_) if line.ends_with('\n') => return line.trim_end().to_string(),
                    _ => assert!(Instant::now() < deadline, "no reply, got {line:?}"),
                }
            }
        }

        /// Wait until the gateway has processed everything sent so far.
        fn sync(&mut self, runtime: &mut Runtime) {
            self.send("PING\r\n");
            assert_eq!(self.line(runtime), "PONG");
        }
    }

    fn start() -> (Runtime, SocketAddr) {
        let mut runtime = Runtime::new();
        let address = runtime.fabric_gateway_start(loopback()).unwrap();
        (runtime, address)
    }

    #[test]
    fn only_loopback_addresses_are_accepted() {
        let mut runtime = Runtime::new();
        for address in ["0.0.0.0:0", "[::]:0", "192.0.2.1:0"] {
            let error = runtime
                .fabric_gateway_start(address.parse().unwrap())
                .unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::InvalidInput, "{address}");
        }
        // Off until started.
        assert_eq!(runtime.fabric_gateway_poll().unwrap(), 0);
    }

    #[test]
    fn clients_publish_subscribe_and_share_queue_groups() {
        let (mut rt, address) = start();
        let mut a = Client::connect(&mut rt, address);
        let mut b = Client::connect(&mut rt, address);
        a.send("CONNECT {\"verbose\":true}\r\n");
        assert_eq!(a.line(&mut rt), "+OK");
        a.send("SUB orders.* 1\r\n");
        assert_eq!(a.line(&mut rt), "+OK");
        a.send("SUB jobs workers 2\r\n");
        assert_eq!(a.line(&mut rt), "+OK");
        b.send("SUB jobs workers 9\r\n");
        b.sync(&mut rt);

        // The payload arrives in two pieces.
        b.send("PUB orders.new _INBOX.1 5\r\nhel");
        rt.fabric_gateway_poll().unwrap();
        b.send("lo\r\n");
        assert_eq!(a.line(&mut rt), "MSG orders.new 1 _INBOX.1 5");
        assert_eq!(a.line(&mut rt), "hello");

        b.send("PUB jobs 1\r\nx\r\nPUB jobs 1\r\ny\r\n");
        assert_eq!(a.line(&mut rt), "MSG jobs 2 1");
        assert_eq!(a.line(&mut rt), "x");
        assert_eq!(b.line(&mut rt), "MSG jobs 9 1");
        assert_eq!(b.line(&mut rt), "y");
    }

    #[test]
    fn unsubscribe_after_maximum_and_disconnect() {
        let (mut rt, address) = start();
        let mut a = Client::connect(&mut rt, address);
        a.send("SUB t 1\r\nUNSUB 1 1\r\nSUB end 2\r\n");
        a.send("PUB t 1\r\n1\r\nPUB t 1\r\n2\r\nPUB end 0\r\n\r\n");
        assert_eq!(a.line(&mut rt), "MSG t 1 1");
        assert_eq!(a.line(&mut rt), "1");
        assert_eq!(a.line(&mut rt), "MSG end 2 0");
        drop(a);
        for _ in 0..100 {
            rt.fabric_gateway_poll().unwrap();
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(rt.fabric_publish_bytes("end", None, b"").unwrap(), 0);
    }

    #[test]
    fn protocol_errors_close_before_later_lines_run() {
        let (mut rt, address) = start();
        let mut listener = Client::connect(&mut rt, address);
        listener.send("SUB > 1\r\n");
        listener.sync(&mut rt);
        for bad in [
            "POST / HTTP/1.1\r\n\r\nPUB x 0\r\n\r\n".to_string(),
            format!("PUB x {}\r\n", MAX_PAYLOAD + 1),
            "PUB x 1\r\nab\r\n".to_string(),
            "a".repeat(MAX_CONTROL_LINE + 1),
        ] {
            let mut client = Client::connect(&mut rt, address);
            client.send(&bad);
            assert!(client.line(&mut rt).starts_with("-ERR "), "{bad:.20}");
            assert_eq!(client.line(&mut rt), "");
        }
        // Nothing sent after an error was published.
        listener.sync(&mut rt);
    }

    #[test]
    fn host_receives_listened_subjects_and_can_answer() {
        let (mut rt, address) = start();
        rt.fabric_gateway_listen("svc.*").unwrap();
        rt.fabric_gateway_listen("svc.echo").unwrap();

        let mut client = Client::connect(&mut rt, address);
        client.send("SUB _INBOX.7 1\r\nPUB other 0\r\n\r\n");
        client.send("PUB svc.echo _INBOX.7 3\r\na\0b\r\n");
        client.sync(&mut rt);
        assert_eq!(
            rt.fabric_gateway_take(),
            vec![FabricGatewayMessage {
                subject: "svc.echo".into(),
                reply: Some("_INBOX.7".into()),
                payload: b"a\0b".to_vec(),
            }]
        );
        assert!(rt.fabric_gateway_take().is_empty());

        assert_eq!(rt.fabric_publish_bytes("_INBOX.7", None, b"ok").unwrap(), 1);
        assert_eq!(client.line(&mut rt), "MSG _INBOX.7 1 2");
        assert_eq!(client.line(&mut rt), "ok");
    }

    #[test]
    fn host_backlog_is_bounded() {
        let (mut rt, address) = start();
        rt.fabric_gateway_listen("big").unwrap();
        let mut client = Client::connect(&mut rt, address);
        let frame = format!("PUB big {MAX_PAYLOAD}\r\n{}\r\n", "x".repeat(MAX_PAYLOAD));
        let count = MAX_HOST_BACKLOG / MAX_PAYLOAD + 2;
        let mut writer = client.0.get_ref().try_clone().unwrap();
        let sender = std::thread::spawn(move || {
            for _ in 0..count {
                writer.write_all(frame.as_bytes()).unwrap();
            }
            writer.write_all(b"PING\r\n").unwrap();
        });
        assert_eq!(client.line(&mut rt), "PONG");
        sender.join().unwrap();
        let held = rt.fabric_gateway_take().len();
        assert_eq!(held, MAX_HOST_BACKLOG / MAX_PAYLOAD - 1);
        assert_eq!(rt.fabric_gateway_dropped(), (count - held) as u64);
    }
}
