//! Method calls over the D-Bus session bus.
//!
//! The wire format is small enough for single method calls that neither a client library nor
//! foreign function calls are justified.
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::linux::net::SocketAddrExt;
use std::os::unix::net::{SocketAddr, UnixStream};
use std::time::Duration;

const MAX_MESSAGE: usize = 1024 * 1024;

pub fn align(bytes: &mut Vec<u8>, boundary: usize) {
    bytes.resize(bytes.len().next_multiple_of(boundary), 0);
}

pub fn put_u32(bytes: &mut Vec<u8>, value: u32) {
    align(bytes, 4);
    bytes.extend(value.to_le_bytes());
}

pub fn put_text(bytes: &mut Vec<u8>, text: &str) {
    put_u32(bytes, text.len() as u32);
    bytes.extend(text.as_bytes());
    bytes.push(0);
}

/// One method call; `body` holds the arguments that `signature` names.
pub struct Call<'a> {
    pub destination: &'a str,
    pub path: &'a str,
    pub interface: &'a str,
    pub member: &'a str,
    pub signature: &'a str,
    pub body: Vec<u8>,
}

impl Call<'_> {
    fn encode(&self, serial: u32) -> Vec<u8> {
        let mut fields = Vec::new();
        let texts = [(1, 'o', self.path), (2, 's', self.interface), (3, 's', self.member), (6, 's', self.destination)];
        for (code, kind, text) in texts {
            align(&mut fields, 8);
            fields.extend([code, 1, kind as u8, 0]);
            put_text(&mut fields, text);
        }
        if !self.signature.is_empty() {
            align(&mut fields, 8);
            fields.extend([8, 1, b'g', 0, self.signature.len() as u8]);
            fields.extend(self.signature.as_bytes());
            fields.push(0);
        }
        // Little endian, method call, no flags, protocol version 1.
        let mut message = vec![b'l', 1, 0, 1];
        for value in [self.body.len() as u32, serial, fields.len() as u32] {
            put_u32(&mut message, value);
        }
        message.extend(fields);
        align(&mut message, 8);
        message.extend(&self.body);
        message
    }
}

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "Invalid message from the session bus")
}

/// The serial number a message replies to, from its header fields.
fn reply_serial(fields: &[u8]) -> Option<u32> {
    let u32_at = |at: usize| Some(u32::from_le_bytes(fields.get(at..at + 4)?.try_into().ok()?));
    let mut at = 0;
    while at < fields.len() {
        at = at.next_multiple_of(8);
        let (code, kind) = (*fields.get(at)?, *fields.get(at + 2)?);
        at += 4;
        match kind {
            b'u' if code == 5 => return u32_at(at),
            b'u' => at += 4,
            b's' | b'o' => at += 5 + u32_at(at)? as usize,
            b'g' => at += 2 + *fields.get(at)? as usize,
            _ => return None,
        }
    }
    None
}

/// The body of the reply to this serial number; none when the call was refused.
fn wait_reply(stream: &mut impl Read, serial: u32) -> io::Result<Option<Vec<u8>>> {
    loop {
        let mut head = [0; 16];
        stream.read_exact(&mut head)?;
        let u32_at = |at: usize| u32::from_le_bytes([head[at], head[at + 1], head[at + 2], head[at + 3]]) as usize;
        let (body, fields) = (u32_at(4), u32_at(12));
        if head[0] != b'l' || body > MAX_MESSAGE || fields > MAX_MESSAGE {
            return Err(invalid());
        }
        let mut rest = vec![0; fields.next_multiple_of(8) + body];
        stream.read_exact(&mut rest)?;
        // 2 is a method return, 3 an error; signals may arrive in between.
        if matches!(head[1], 2 | 3) && reply_serial(&rest[..fields]) == Some(serial) {
            return Ok((head[1] == 2).then(|| rest.split_off(fields.next_multiple_of(8))));
        }
    }
}

fn open() -> io::Result<UnixStream> {
    let runtime = || std::env::var("XDG_RUNTIME_DIR").map(|folder| format!("unix:path={folder}/bus"));
    let addresses = std::env::var("DBUS_SESSION_BUS_ADDRESS").or_else(|_| runtime()).unwrap_or_default();
    let options = addresses.split(';').filter_map(|address| address.strip_prefix("unix:"));
    let sockets = options.flat_map(|options| options.split(',')).filter_map(|option| option.split_once('='));
    let connect = |(kind, name): (&str, &str)| match kind {
        "path" => Some(UnixStream::connect(name)),
        "abstract" => Some(SocketAddr::from_abstract_name(name).and_then(|address| UnixStream::connect_addr(&address))),
        _ => None,
    };
    let missing = || Err(io::Error::new(io::ErrorKind::NotFound, "No session bus"));
    sockets.filter_map(connect).find(Result::is_ok).unwrap_or_else(missing)
}

/// An authenticated connection to the session bus.
pub struct Session {
    stream: UnixStream,
    reader: BufReader<UnixStream>,
    serial: u32,
}

impl Session {
    /// `timeout` limits each read and write.
    pub fn connect(timeout: Duration) -> io::Result<Self> {
        let mut stream = open()?;
        stream.set_read_timeout(Some(timeout))?;
        stream.set_write_timeout(Some(timeout))?;
        let user = crate::paths::hex(rustix::process::getuid().as_raw().to_string().as_bytes());
        stream.write_all(format!("\0AUTH EXTERNAL {user}\r\n").as_bytes())?;
        let mut reader = BufReader::new(stream.try_clone()?);
        let mut answer = String::new();
        reader.by_ref().take(1024).read_line(&mut answer)?;
        if !answer.starts_with("OK") {
            return Err(io::Error::new(io::ErrorKind::PermissionDenied, "The session bus refused the connection"));
        }
        stream.write_all(b"BEGIN\r\n")?;
        let mut session = Self { stream, reader, serial: 0 };
        let bus = "org.freedesktop.DBus";
        let path = "/org/freedesktop/DBus";
        session.call(&Call { destination: bus, path, interface: bus, member: "Hello", signature: "", body: Vec::new() })?;
        Ok(session)
    }

    /// The body of the reply; none when the call was refused.
    pub fn call(&mut self, call: &Call) -> io::Result<Option<Vec<u8>>> {
        self.serial += 1;
        self.stream.write_all(&call.encode(self.serial))?;
        wait_reply(&mut self.reader, self.serial)
    }
}
