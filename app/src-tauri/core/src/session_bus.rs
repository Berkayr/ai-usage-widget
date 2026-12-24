//! Method calls and small services over the D-Bus session bus.
//!
//! The wire format is small enough for the few messages here that neither a client library nor
//! foreign function calls are justified.
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::fd::{AsFd, BorrowedFd};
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

pub fn put_signature(bytes: &mut Vec<u8>, signature: &str) {
    bytes.push(signature.len() as u8);
    bytes.extend(signature.as_bytes());
    bytes.push(0);
}

/// An array whose elements `fill` writes; `boundary` is the alignment of one element.
pub fn put_array(bytes: &mut Vec<u8>, boundary: usize, fill: impl FnOnce(&mut Vec<u8>)) {
    put_u32(bytes, 0);
    let length_at = bytes.len() - 4;
    // The padding before the first element does not count.
    align(bytes, boundary);
    let start = bytes.len();
    fill(bytes);
    let length = (bytes.len() - start) as u32;
    bytes[length_at..length_at + 4].copy_from_slice(&length.to_le_bytes());
}

/// Reads the arguments of a message in order; none once they end or make no sense.
pub struct Arguments<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Arguments<'a> {
    pub fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, at: 0 }
    }

    pub fn u32(&mut self) -> Option<u32> {
        let at = self.at.next_multiple_of(4);
        self.at = at + 4;
        Some(u32::from_le_bytes(self.bytes.get(at..at + 4)?.try_into().ok()?))
    }

    pub fn i32(&mut self) -> Option<i32> {
        self.u32().map(u32::cast_signed)
    }

    pub fn text(&mut self) -> Option<&'a str> {
        let length = self.u32()? as usize;
        let start = self.at;
        self.at = start.checked_add(length)?.checked_add(1)?;
        std::str::from_utf8(self.bytes.get(start..start + length)?).ok()
    }

    pub fn signature(&mut self) -> Option<&'a str> {
        let length = usize::from(*self.bytes.get(self.at)?);
        let start = self.at + 1;
        self.at = start + length + 1;
        std::str::from_utf8(self.bytes.get(start..start + length)?).ok()
    }

    /// An array of 4-byte aligned elements that `read` takes one at a time.
    pub fn array<T>(&mut self, mut read: impl FnMut(&mut Self) -> Option<T>) -> Option<Vec<T>> {
        let end = self.u32()? as usize + self.at;
        if end > self.bytes.len() {
            return None;
        }
        let mut items = Vec::new();
        while self.at < end {
            items.push(read(self)?);
        }
        Some(items)
    }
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

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Call = 1,
    Reply = 2,
    Refusal = 3,
    Signal = 4,
}

/// Codes of the header fields.
mod field {
    pub const PATH: u8 = 1;
    pub const INTERFACE: u8 = 2;
    pub const MEMBER: u8 = 3;
    pub const ERROR: u8 = 4;
    pub const REPLY_TO: u8 = 5;
    pub const DESTINATION: u8 = 6;
    pub const SENDER: u8 = 7;
    pub const SIGNATURE: u8 = 8;
}

/// A message from another program; what it does not say is empty.
#[derive(Debug)]
pub struct Message {
    pub kind: Kind,
    pub serial: u32,
    pub reply_to: Option<u32>,
    pub sender: String,
    pub path: String,
    pub interface: String,
    pub member: String,
    pub body: Vec<u8>,
    wants_reply: bool,
}

struct Outgoing<'a> {
    kind: Kind,
    reply_to: Option<u32>,
    /// Header fields with text, by code; an empty text leaves the field out.
    texts: &'a [(u8, &'a str)],
    signature: &'a str,
    body: &'a [u8],
}

impl Outgoing<'_> {
    fn encode(&self, serial: u32) -> Vec<u8> {
        let mut fields = Vec::new();
        for (code, text) in self.texts.iter().filter(|(_, text)| !text.is_empty()) {
            align(&mut fields, 8);
            fields.extend([*code, 1, if *code == field::PATH { b'o' } else { b's' }, 0]);
            put_text(&mut fields, text);
        }
        if let Some(reply_to) = self.reply_to {
            align(&mut fields, 8);
            fields.extend([field::REPLY_TO, 1, b'u', 0]);
            put_u32(&mut fields, reply_to);
        }
        if !self.signature.is_empty() {
            align(&mut fields, 8);
            fields.extend([field::SIGNATURE, 1, b'g', 0]);
            put_signature(&mut fields, self.signature);
        }
        // Little endian, no flags, protocol version 1.
        let mut message = vec![b'l', self.kind as u8, 0, 1];
        for value in [self.body.len() as u32, serial, fields.len() as u32] {
            put_u32(&mut message, value);
        }
        message.extend(fields);
        align(&mut message, 8);
        message.extend(self.body);
        message
    }
}

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "Invalid message from the session bus")
}

impl Message {
    /// None for a kind of message that this version of the protocol does not know.
    fn read(stream: &mut impl Read) -> io::Result<Option<Self>> {
        let mut head = [0; 16];
        stream.read_exact(&mut head)?;
        let u32_at = |at: usize| u32::from_le_bytes([head[at], head[at + 1], head[at + 2], head[at + 3]]);
        let (body, fields) = (u32_at(4) as usize, u32_at(12) as usize);
        if head[0] != b'l' || body > MAX_MESSAGE || fields > MAX_MESSAGE {
            return Err(invalid());
        }
        let mut rest = vec![0; fields.next_multiple_of(8) + body];
        stream.read_exact(&mut rest)?;
        let kind = match head[1] {
            1 => Kind::Call,
            2 => Kind::Reply,
            3 => Kind::Refusal,
            4 => Kind::Signal,
            _ => return Ok(None),
        };
        let mut message = Self {
            kind,
            serial: u32_at(8),
            reply_to: None,
            sender: String::new(),
            path: String::new(),
            interface: String::new(),
            member: String::new(),
            body: rest.split_off(fields.next_multiple_of(8)),
            wants_reply: kind == Kind::Call && head[2] & 1 == 0,
        };
        message.read_fields(&rest[..fields]).ok_or_else(invalid)?;
        Ok(Some(message))
    }

    fn read_fields(&mut self, fields: &[u8]) -> Option<()> {
        let mut reader = Arguments::new(fields);
        while reader.at < fields.len() {
            reader.at = reader.at.next_multiple_of(8);
            let code = *fields.get(reader.at)?;
            reader.at += 1;
            match reader.signature()? {
                "u" => {
                    let value = reader.u32()?;
                    if code == field::REPLY_TO {
                        self.reply_to = Some(value);
                    }
                }
                "s" | "o" => {
                    let text = reader.text()?.to_owned();
                    match code {
                        field::PATH => self.path = text,
                        field::INTERFACE => self.interface = text,
                        field::MEMBER => self.member = text,
                        field::SENDER => self.sender = text,
                        _ => {}
                    }
                }
                "g" => {
                    reader.signature()?;
                }
                _ => return None,
            }
        }
        Some(())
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

    fn send(&mut self, message: &Outgoing) -> io::Result<u32> {
        self.serial += 1;
        self.stream.write_all(&message.encode(self.serial))?;
        Ok(self.serial)
    }

    /// Does not wait for the reply, which names the returned serial number.
    pub fn start_call(&mut self, call: &Call) -> io::Result<u32> {
        let texts = [
            (field::PATH, call.path),
            (field::INTERFACE, call.interface),
            (field::MEMBER, call.member),
            (field::DESTINATION, call.destination),
        ];
        self.send(&Outgoing { kind: Kind::Call, reply_to: None, texts: &texts, signature: call.signature, body: &call.body })
    }

    /// The body of the reply; none when the call was refused. Other messages are dropped meanwhile.
    pub fn call(&mut self, call: &Call) -> io::Result<Option<Vec<u8>>> {
        let serial = self.start_call(call)?;
        loop {
            let message = self.receive()?;
            if matches!(message.kind, Kind::Reply | Kind::Refusal) && message.reply_to == Some(serial) {
                return Ok((message.kind == Kind::Reply).then_some(message.body));
            }
        }
    }

    pub fn reply(&mut self, to: &Message, signature: &str, body: &[u8]) -> io::Result<()> {
        self.answer(to, Kind::Reply, "", signature, body)
    }

    pub fn refuse(&mut self, to: &Message, error: &str) -> io::Result<()> {
        self.answer(to, Kind::Refusal, error, "", &[])
    }

    fn answer(&mut self, to: &Message, kind: Kind, error: &str, signature: &str, body: &[u8]) -> io::Result<()> {
        if to.wants_reply {
            let texts = [(field::ERROR, error), (field::DESTINATION, to.sender.as_str())];
            self.send(&Outgoing { kind, reply_to: Some(to.serial), texts: &texts, signature, body })?;
        }
        Ok(())
    }

    /// A signal without arguments, for whoever listens.
    pub fn signal(&mut self, path: &str, interface: &str, member: &str) -> io::Result<()> {
        let texts = [(field::PATH, path), (field::INTERFACE, interface), (field::MEMBER, member)];
        self.send(&Outgoing { kind: Kind::Signal, reply_to: None, texts: &texts, signature: "", body: &[] })?;
        Ok(())
    }

    pub fn receive(&mut self) -> io::Result<Message> {
        loop {
            if let Some(message) = Message::read(&mut self.reader)? {
                return Ok(message);
            }
        }
    }

    /// Whether a message has arrived that waiting for the connection would not report.
    pub fn has_buffered(&self) -> bool {
        !self.reader.buffer().is_empty()
    }
}

impl AsFd for Session {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.stream.as_fd()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_survives_the_wire() {
        let mut body = Vec::new();
        put_array(&mut body, 4, |bytes| ["a", "longer"].iter().for_each(|text| put_text(bytes, text)));
        put_u32(&mut body, 7);
        let texts = [(field::PATH, "/Menu"), (field::MEMBER, "Event"), (field::SENDER, ":1.5"), (field::INTERFACE, "")];
        let sent = Outgoing { kind: Kind::Call, reply_to: Some(3), texts: &texts, signature: "asu", body: &body };
        let message = Message::read(&mut sent.encode(9).as_slice()).unwrap().unwrap();
        assert_eq!((message.kind, message.serial, message.reply_to), (Kind::Call, 9, Some(3)));
        assert_eq!((message.path.as_str(), message.member.as_str()), ("/Menu", "Event"));
        assert_eq!((message.sender.as_str(), message.interface.as_str()), (":1.5", ""));
        let mut arguments = Arguments::new(&message.body);
        assert_eq!(arguments.array(Arguments::text), Some(vec!["a", "longer"]));
        assert_eq!((arguments.u32(), arguments.u32()), (Some(7), None));
    }

    #[test]
    fn a_broken_message_is_refused() {
        let mut arguments = Arguments::new(&[255, 255, 255, 255, 0]);
        assert_eq!(arguments.array(Arguments::u32), None);
        assert_eq!(Arguments::new(&[9, 0, 0, 0, b'a']).text(), None);
        assert!(Message::read(&mut [0; 16].as_slice()).is_err());
    }
}
