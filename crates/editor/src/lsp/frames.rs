//! A frame that is no message is refused and the session goes on. Only a frame whose end is unknown (no
//! `Content-Length`) gives up the stream.

use lsp_server::{ErrorCode, Message, Notification, Request, RequestId, Response};
use serde_json::{Value as Json, json};

#[derive(Clone, Debug, serde::Serialize)]
#[serde(untagged)]
pub(super) enum Out {
    Message(Message),
    Refused(Json),
}

impl From<Message> for Out {
    fn from(message: Message) -> Out {
        Out::Message(message)
    }
}

fn refuse(code: ErrorCode, id: Json, why: &str) -> Json {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code as i32, "message": why } })
}

pub(super) fn parse(text: &[u8]) -> Result<Message, Json> {
    let Ok(value) = serde_json::from_slice::<Json>(text) else {
        return Err(refuse(ErrorCode::ParseError, Json::Null, "the message is not valid JSON"));
    };
    let invalid = |id: Json, why| Err(refuse(ErrorCode::InvalidRequest, id, why));
    let Json::Object(mut fields) = value else {
        return invalid(Json::Null, "the message is not a JSON object");
    };
    let id = fields.remove("id");
    let params = fields.remove("params").unwrap_or_default();
    let shown = id.clone().filter(|id| id.is_number() || id.is_string()).unwrap_or_default();
    let known = match id.map(serde_json::from_value::<RequestId>) {
        Some(Err(_)) => return invalid(shown, "`id` is not a string or a 32-bit integer"),
        known => known.and_then(Result::ok),
    };
    match (fields.remove("method"), known) {
        (Some(Json::String(method)), Some(id)) => Ok(Request { id, method, params }.into()),
        (Some(Json::String(method)), None) => Ok(Notification { method, params }.into()),
        (Some(_), _) => invalid(shown, "`method` is not a string"),
        (None, Some(id)) => match (fields.remove("result"), fields.remove("error")) {
            (None | Some(Json::Null), Some(error)) if !error.is_null() => match serde_json::from_value(error) {
                Ok(error) => Ok(Response { id, response_result: Err(error) }.into()),
                Err(_) => invalid(shown, "`error` is not an error object"),
            },
            (Some(result), _) => Ok(Response { id, response_result: Ok(result) }.into()),
            _ => invalid(shown, "the message has no `method`, `result` or `error`"),
        },
        (None, None) => invalid(Json::Null, "the message has no `method`"),
    }
}

pub(super) use stream::{Client, In, open};

mod stream {
    use super::{Out, parse, refuse};
    use crossbeam_channel::{Receiver, Sender, unbounded};
    use lsp_server::{ErrorCode, Message};
    use serde_json::{Value as Json, json};
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpStream;
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    pub(in crate::lsp) enum In {
        Message(Message),
        /// a reader sending it itself would keep its sender past the session
        Refused(Json),
        End(Option<String>),
    }

    pub(in crate::lsp) struct Client {
        pub out: Sender<Out>,
        pub incoming: Receiver<In>,
        writer: std::thread::JoinHandle<()>,
    }

    impl Client {
        /// Does not wait for the reader, which may sit in a read the client never ends.
        pub fn close(self) {
            drop((self.out, self.incoming));
            let _ = self.writer.join();
        }
    }

    /// a stream without line ends fills no memory
    const HEADER: u64 = 64 * 1024;

    pub(super) fn frame(stream: &mut impl BufRead) -> Result<Option<Vec<u8>>, String> {
        frame_of(stream, u64::MAX)
    }

    /// A frame of at most `most` bytes.
    fn frame_of(stream: &mut impl BufRead, most: u64) -> Result<Option<Vec<u8>>, String> {
        let (mut size, mut begun) = (None::<u64>, false);
        loop {
            let mut line = Vec::new();
            stream.by_ref().take(HEADER).read_until(b'\n', &mut line).map_err(|e| e.to_string())?;
            if line.is_empty() && !begun {
                return Ok(None);
            }
            if !line.ends_with(b"\n") {
                return Err("the client's stream ended inside a message header".into());
            }
            let line = String::from_utf8_lossy(&line);
            match line.trim().split_once(':') {
                // a web page can send a POST to a port of this machine with a message as its body
                field if !line.trim().is_empty() && field.is_none_or(|(name, _)| name.trim().contains(' ')) => {
                    return Err(format!("`{}` is no header of a message", crate::util::elide(line.trim(), 60)));
                }
                Some((name, value)) if name.trim().eq_ignore_ascii_case("Content-Length") => {
                    let length = value.trim().parse();
                    size = Some(length.map_err(|_| {
                        format!("the client sent the Content-Length `{}`, which is no length", value.trim())
                    })?);
                }
                None if line.trim().is_empty() => match size {
                    Some(_) => break,
                    None if begun => {
                        return Err("the client sent a message without Content-Length, so its end is unknown".into());
                    }
                    None => continue,
                },
                _ => {}
            }
            begun = true;
        }
        let size = size.unwrap_or_default();
        if size > most {
            return Err(format!("a message of {size} bytes before the secret was told"));
        }
        let mut body = Vec::new();
        stream.by_ref().take(size).read_to_end(&mut body).map_err(|e| e.to_string())?;
        match body.len() as u64 == size {
            true => Ok(Some(body)),
            false => Err("the client's stream ended inside a message".into()),
        }
    }

    fn write(stream: &mut impl Write, out: &Out) -> std::io::Result<()> {
        match out {
            Out::Message(message) => message.write(stream),
            Out::Refused(error) => {
                let text = error.to_string();
                write!(stream, "Content-Length: {}\r\n\r\n{text}", text.len())?;
                stream.flush()
            }
        }
    }

    /// An `initialize` names the client's abilities: tens of kilobytes.
    const FIRST: u64 = 1 << 20;
    const HANDSHAKE: Duration = Duration::from_secs(10);
    /// Connections heard at once. The next waits in the port's queue.
    const STRANGERS: usize = 32;

    /// Reads end at `until`, however the bytes trickle in.
    struct Timed {
        socket: TcpStream,
        until: Option<Instant>,
    }

    impl Read for Timed {
        fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
            if let Some(until) = self.until {
                let left = until.saturating_duration_since(Instant::now()).max(Duration::from_millis(1));
                self.socket.set_read_timeout(Some(left))?;
            }
            self.socket.read(buffer)
        }
    }

    type Admitted = (std::io::Chain<std::io::Cursor<Vec<u8>>, BufReader<Timed>>, TcpStream);

    /// The connection, if it opens with an `initialize` that tells `secret`. Its bytes are all still to be read.
    fn admit(mut socket: TcpStream, secret: &str) -> Option<Admitted> {
        socket.set_nonblocking(false).ok()?;
        let until = Some(Instant::now() + HANDSHAKE);
        let mut input = BufReader::new(Timed { socket: socket.try_clone().ok()?, until });
        let body = frame_of(&mut input, FIRST).ok()??;
        let Ok(Message::Request(first)) = parse(&body) else { return None };
        if first.method != "initialize" || !super::super::tells(&first.params, secret) {
            let why = format!("`initializationOptions.token` is not {}", super::super::TOKEN_VAR);
            let _ = write(&mut socket, &Out::Refused(refuse(ErrorCode::InvalidRequest, json!(first.id), &why)));
            return None;
        }
        input.get_mut().until = None;
        socket.set_read_timeout(None).ok()?;
        let mut read = format!("Content-Length: {}\r\n\r\n", body.len()).into_bytes();
        read.extend(body);
        Some((std::io::Cursor::new(read).chain(input), socket))
    }

    /// The first connection that tells the secret. Every other is closed, and the server goes on waiting.
    fn wait_for(listener: std::net::TcpListener, secret: &str) -> Result<Admitted, String> {
        listener.set_nonblocking(true).map_err(|e| e.to_string())?;
        let (won, winner) = unbounded();
        let heard = Arc::new(());
        loop {
            if let Ok(admitted) = winner.try_recv() {
                return Ok(admitted);
            }
            match (Arc::strong_count(&heard) <= STRANGERS).then(|| listener.accept()) {
                Some(Ok((socket, _))) => {
                    let (won, heard, secret) = (won.clone(), heard.clone(), secret.to_string());
                    std::thread::spawn(move || {
                        if let Some(admitted) = admit(socket, &secret) {
                            let _ = won.send(admitted);
                        }
                        drop(heard);
                    });
                }
                Some(Err(e)) if e.kind() != std::io::ErrorKind::WouldBlock => return Err(e.to_string()),
                _ => std::thread::sleep(Duration::from_millis(20)),
            }
        }
    }

    /// It may read and write files as this user, so a TCP client tells `secret` before it is served. `token` says the
    /// user set it.
    pub(in crate::lsp) fn open(port: Option<(&str, u16)>, secret: &str, token: bool) -> Result<Client, String> {
        let Some(address) = port else {
            return Ok(serve(BufReader::new(std::io::stdin()), std::io::stdout()));
        };
        let listener = std::net::TcpListener::bind(address).map_err(|e| e.to_string())?;
        if !token && !listener.local_addr().is_ok_and(|a| a.ip().is_loopback()) {
            return Err(format!(
                "`{}` lets other machines in: set {} to a secret and send it as `initializationOptions.token`",
                address.0,
                super::super::TOKEN_VAR
            ));
        }
        let (input, socket) = wait_for(listener, secret)?;
        Ok(serve(input, socket))
    }

    fn serve(mut input: impl BufRead + Send + 'static, mut output: impl Write + Send + 'static) -> Client {
        let (out, to_write) = unbounded::<Out>();
        let (heard, incoming) = unbounded();
        let unheard = heard.clone();
        std::thread::spawn(move || {
            loop {
                let next = match frame(&mut input) {
                    Ok(Some(body)) => parse(&body).map_or_else(In::Refused, In::Message),
                    Ok(None) => In::End(None),
                    Err(why) => {
                        let _ = heard.send(In::Refused(refuse(ErrorCode::ParseError, Json::Null, &why)));
                        In::End(Some(why))
                    }
                };
                let end = matches!(next, In::End(_));
                if heard.send(next).is_err() || end {
                    return;
                }
            }
        });
        let writer = std::thread::spawn(move || {
            for message in to_write {
                if write(&mut output, &message).is_err() {
                    let _ = unheard.send(In::End(None));
                    return;
                }
            }
        });
        Client { out, incoming, writer }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frame_that_is_no_message_names_its_error() {
        let refused = |text: &str| {
            let error = parse(text.as_bytes()).expect_err(text);
            (error["error"]["code"].as_i64().unwrap(), error["id"].clone())
        };
        assert_eq!(refused("{not json!!}"), (-32700, Json::Null));
        assert_eq!(refused(""), (-32700, Json::Null));
        assert_eq!(refused("[]"), (-32600, Json::Null));
        assert_eq!(refused("{}"), (-32600, Json::Null));
        assert_eq!(refused(r#"{"id":5}"#), (-32600, json!(5)));
        assert_eq!(refused(r#"{"id":6,"method":5}"#), (-32600, json!(6)));
        assert_eq!(refused(r#"{"id":3000000000,"method":"m"}"#), (-32600, json!(3_000_000_000_u64)));
        assert_eq!(refused(r#"{"id":null,"method":"m"}"#), (-32600, Json::Null));
        assert_eq!(refused(r#"{"id":"a","error":7}"#), (-32600, json!("a")));
    }

    #[test]
    fn messages_are_read_as_what_they_are() {
        let read = |text: &str| parse(text.as_bytes()).expect(text);
        assert!(
            matches!(read(r#"{"id":"a","method":"m","params":[1]}"#), Message::Request(r) if r.params == json!([1]))
        );
        assert!(matches!(read(r#"{"method":"exit"}"#), Message::Notification(n) if n.method == "exit"));
        let answered = |text: &str| matches!(read(text), Message::Response(r) if r.response_result.is_ok());
        assert!(answered(r#"{"id":1,"result":null}"#));
        assert!(answered(r#"{"id":1,"result":2,"error":null}"#));
        assert!(!answered(r#"{"id":1,"error":{"code":1,"message":"x"}}"#));
    }

    #[test]
    fn frames_are_found_by_their_length() {
        let all = |mut bytes: &[u8]| {
            let mut found = Vec::new();
            loop {
                match stream::frame(&mut bytes) {
                    Ok(Some(body)) => found.push(String::from_utf8(body).unwrap()),
                    Ok(None) => return (found, None),
                    Err(why) => return (found, Some(why)),
                }
            }
        };
        let good = b"Content-Length: 2\r\n\r\n{}\r\n\r\ncontent-length:1\nX-Other: y\n\n1";
        assert_eq!(all(good), (vec!["{}".to_string(), "1".to_string()], None));
        for lost in [
            "X: 1\r\n\r\n{}",
            "Content-Length: -1\r\n\r\n",
            "Content-Length: 9\r\n\r\n{}",
            "Content-Le",
            "POST / HTTP/1.1\r\nContent-Length: 2\r\n\r\n{}",
            "POST /a:b HTTP/1.1\r\n",
        ] {
            assert!(all(lost.as_bytes()).1.is_some(), "{lost:?}");
        }
        assert!(all(b"Content-Length: 18446744073709551615\r\n\r\n{}").1.is_some());
    }
}
