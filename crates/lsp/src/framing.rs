//! Messages on a stream of bytes: header lines, an empty line, then a body of `Content-Length` bytes.

use std::io::{self, BufRead, Read, Write};

/// A longer body is a broken message.
pub(crate) const MAX_BODY: usize = 256 << 20;
/// A longer header line is broken. Without this limit, a stream without line breaks fills the memory.
const MAX_LINE: u64 = 4096;

/// Reads one message. `None`: the stream ended between two messages.
pub(crate) fn read(reader: &mut impl BufRead) -> io::Result<Option<Vec<u8>>> {
    let mut length = None;
    let mut line = Vec::new();
    let mut first = true;
    loop {
        line.clear();
        reader
            .by_ref()
            .take(MAX_LINE)
            .read_until(b'\n', &mut line)?;
        if line.is_empty() {
            return if first {
                Ok(None)
            } else {
                Err(broken("the stream ended in a header"))
            };
        }
        first = false;
        let Some(text) = line.strip_suffix(b"\n") else {
            return Err(broken("a header line is too long or has no end"));
        };
        let text = text.strip_suffix(b"\r").unwrap_or(text);
        if text.is_empty() {
            break;
        }
        let text = std::str::from_utf8(text).map_err(|_| broken("a header is not UTF-8"))?;
        let (name, value) = text
            .split_once(':')
            .ok_or_else(|| broken(format!("a header without a colon: {text:?}")))?;
        if name.trim().eq_ignore_ascii_case("content-length") {
            let value = value
                .trim()
                .parse::<usize>()
                .ok()
                .filter(|&value| value <= MAX_BODY)
                .ok_or_else(|| broken(format!("a wrong Content-Length: {value:?}")))?;
            length = Some(value);
        }
    }
    let length = length.ok_or_else(|| broken("a header without Content-Length"))?;
    // The buffer grows with the bytes that really come, not with the length that the header says.
    let mut body = Vec::with_capacity(length.min(64 << 10));
    reader.take(length as u64).read_to_end(&mut body)?;
    if body.len() < length {
        return Err(broken("the stream ended in a body"));
    }
    Ok(Some(body))
}

pub(crate) fn write(writer: &mut impl Write, body: &[u8]) -> io::Result<()> {
    write!(writer, "Content-Length: {}\r\n\r\n", body.len())?;
    writer.write_all(body)?;
    writer.flush()
}

fn broken(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

#[cfg(test)]
mod tests {
    use std::io::BufReader;

    use super::*;

    fn framed(bodies: &[&[u8]]) -> Vec<u8> {
        let mut bytes = Vec::new();
        for body in bodies {
            write(&mut bytes, body).unwrap();
        }
        bytes
    }

    fn read_all(reader: &mut impl BufRead) -> io::Result<Vec<Vec<u8>>> {
        let mut bodies = Vec::new();
        while let Some(body) = read(reader)? {
            bodies.push(body);
        }
        Ok(bodies)
    }

    /// Gives one byte for each read, as a pipe can.
    struct OneByte<'a>(&'a [u8]);

    impl Read for OneByte<'_> {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            let n = self.0.len().min(buf.len()).min(1);
            buf[..n].copy_from_slice(&self.0[..n]);
            self.0 = &self.0[n..];
            Ok(n)
        }
    }

    #[test]
    fn reads_messages_in_any_pieces() {
        let mut bytes = framed(&["{\"a\":\"я😀\"}".as_bytes(), b"{}"]);
        bytes.extend_from_slice(
            b"Content-Type: application/vscode-jsonrpc; charset=utf-8\r\nContent-Length: 2\r\n\r\n[]",
        );
        let expected = vec![
            "{\"a\":\"я😀\"}".as_bytes().to_vec(),
            b"{}".to_vec(),
            b"[]".to_vec(),
        ];
        assert_eq!(read_all(&mut &bytes[..]).unwrap(), expected);
        let mut slow = BufReader::with_capacity(1, OneByte(&bytes));
        assert_eq!(read_all(&mut slow).unwrap(), expected);

        let big = vec![b'x'; 20 << 20];
        let bytes = framed(&[&big, b"{}"]);
        assert!(
            read(&mut &bytes[..bytes.len() - 30]).is_err(),
            "the stream ends in a body"
        );
        assert_eq!(
            read_all(&mut &bytes[..]).unwrap(),
            vec![big, b"{}".to_vec()]
        );
    }

    #[test]
    fn refuses_broken_headers() {
        let long_line = vec![b'a'; 1 << 20];
        for bytes in [
            &b"Content-Length: abc\r\n\r\n{}"[..],
            b"Content-Type: x\r\n\r\n{}",
            b"Content-Length 2\r\n\r\n{}",
            b"Content-Length: 99999999999999\r\n\r\n{}",
            b"Content-Length: 2\r\n",
            &long_line,
        ] {
            assert!(
                read(&mut &bytes[..]).is_err(),
                "{:?}",
                String::from_utf8_lossy(&bytes[..bytes.len().min(40)])
            );
        }
    }
}
