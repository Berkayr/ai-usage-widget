//! Where commands read and print: the process's own streams, or a caller that runs them on one of its threads.
use std::cell::RefCell;
use std::io::{self, Cursor, Read, Write};

struct Streams {
    input: Cursor<Vec<u8>>,
    output: Vec<u8>,
}

thread_local! {
    static STREAMS: RefCell<Option<Streams>> = const { RefCell::new(None) };
}

/// Whether the command runs inside another program, which must not be started again as a worker.
pub fn is_embedded() -> bool {
    STREAMS.with_borrow(Option::is_some)
}

/// Print bytes; a closed pipe is not an error.
pub fn print(bytes: &[u8]) {
    STREAMS.with_borrow_mut(|streams| match streams {
        Some(streams) => streams.output.extend_from_slice(bytes),
        None => drop(io::stdout().write_all(bytes)),
    });
}

/// Read at most `limit` bytes of input.
pub fn read(limit: u64) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    STREAMS.with_borrow_mut(|streams| match streams {
        Some(streams) => (&mut streams.input).take(limit).read_to_end(&mut bytes),
        None => io::stdin().take(limit).read_to_end(&mut bytes),
    })?;
    Ok(bytes)
}

/// Run a command with `input` as its standard input, and return its result with what it printed.
pub fn embed<T>(input: Vec<u8>, command: impl FnOnce() -> T) -> (T, Vec<u8>) {
    STREAMS.set(Some(Streams { input: Cursor::new(input), output: Vec::new() }));
    let result = command();
    (result, STREAMS.take().map(|streams| streams.output).unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_commands_use_the_callers_streams() {
        let (is_inside, output) = embed(b"input".to_vec(), || {
            print(&read(3).unwrap());
            print(b"!");
            is_embedded()
        });
        assert!(is_inside && !is_embedded());
        assert_eq!(output, b"inp!");
    }
}
