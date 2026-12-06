//! One blocking accept thread, no idle polling or async executor. The
//! transport never receives a clipboard handle or access to a mutable catalog.
use anyhow::Result;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    io::{self, BufRead, BufReader, Read, Write},
    net::{Shutdown, SocketAddr, TcpListener, TcpStream},
    sync::{
        Arc, LazyLock, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
const VERSIONS: [&str; 3] = ["2025-03-26", "2025-06-18", "2025-11-25"];
const TIMEOUT: Duration = Duration::from_secs(5);
const HEADER_LIMIT: usize = 16384;
const BODY_LIMIT: usize = 1048576;
const MAX_CLIENTS: usize = 24;
type Dispatch = dyn Fn(&str, &Value) -> Result<Value> + Send + Sync + 'static;
static TOOLS: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../tools.json")).expect("embedded MCP catalog")
});

fn error(id: &Value, code: i32, message: &str) -> Value {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}})
}
fn rpc(message: &Value, dispatch: &Dispatch) -> Option<Value> {
    let id = &message["id"];
    let has_id = message.get("id").is_some();
    if message["jsonrpc"] != "2.0" || has_id && !(id.is_string() || id.is_number()) {
        return Some(error(&Value::Null, -32600, "Invalid JSON-RPC 2.0 message."));
    }
    let Some(method) = message["method"].as_str().filter(|s| !s.trim().is_empty()) else {
        if has_id && (message.get("result").is_some() ^ message.get("error").is_some()) {
            return None;
        }
        return Some(error(id, -32600, "JSON-RPC method is required."));
    };
    let invalid = |reason: &str| Some(error(id, -32602, reason));
    if message.get("params").is_some_and(|p| !p.is_object()) {
        return invalid("MCP params must be an object.");
    }
    if !has_id {
        return None;
    }
    let p = &message["params"];
    let result = match method {
        "ping" => json!({}),
        "initialize" => {
            let Some(version) = p["protocolVersion"]
                .as_str()
                .filter(|s| !s.trim().is_empty())
            else {
                return invalid("initialize requires protocolVersion.");
            };
            let version = if VERSIONS.contains(&version) {
                version
            } else {
                VERSIONS[2]
            };
            json!({"protocolVersion":version,"capabilities":{"tools":{"listChanged":false}},
                "serverInfo":{"name":"delete-newline","title":"Delete Newline","version":env!("CARGO_PKG_VERSION")},
                "instructions":include_str!("../instructions.txt")})
        }
        "tools/list" => TOOLS.clone(),
        "tools/call" => {
            let Some(name) = p["name"].as_str() else {
                return invalid("tools/call requires params.name.");
            };
            if !TOOLS["tools"]
                .as_array()
                .unwrap()
                .iter()
                .any(|t| t["name"] == name)
            {
                return invalid("Unknown tool.");
            }
            let empty = json!({});
            let args = p.get("arguments").unwrap_or(&empty);
            if !args.is_object() {
                return invalid("Tool arguments must be an object.");
            }
            match dispatch(name, args) {
                Ok(v) => {
                    let mut res =
                        json!({"isError":false,"content":[{"type":"text","text":v.to_string()}]});
                    res["structuredContent"] = v;
                    res
                }
                Err(e) => {
                    json!({"isError":true,"content":[{"type":"text","text":format!("{e:#}")}]})
                }
            }
        }
        _ => return Some(error(id, -32601, "Method not found.")),
    };
    let mut response = json!({"jsonrpc":"2.0","id":id});
    response["result"] = result;
    Some(response)
}
fn loopback(value: &str, origin: bool) -> bool {
    let value = value.to_ascii_lowercase();
    let host = if origin {
        let Some(s) = value
            .strip_prefix("http://")
            .or_else(|| value.strip_prefix("https://"))
        else {
            return false;
        };
        s.strip_suffix('/').unwrap_or(s)
    } else {
        value.as_str()
    };
    ["localhost", "127.0.0.1", "[::1]"].iter().any(|h| {
        host == *h
            || host
                .strip_prefix(h)
                .and_then(|v| v.strip_prefix(':'))
                .is_some_and(|port| {
                    port.bytes().all(|b| b.is_ascii_digit()) && port.parse::<u16>().is_ok()
                })
    })
}
type Http<T> = std::result::Result<T, u16>;
fn line(reader: &mut impl BufRead, buffer: &mut Vec<u8>, left: &mut usize) -> Http<()> {
    let pos = buffer.len();
    let n = reader
        .take(*left as u64 + 1)
        .read_until(b'\n', buffer)
        .map_err(|_| 400u16)?;
    *left = left.checked_sub(n).ok_or(431u16)?;
    if !buffer[pos..].ends_with(b"\r\n") {
        return Err(400);
    }
    Ok(())
}
fn request(mut r: impl BufRead) -> Http<Vec<u8>> {
    let mut buf = Vec::with_capacity(512);
    let mut left = HEADER_LIMIT;
    loop {
        line(&mut r, &mut buf, &mut left)?;
        if buf.ends_with(b"\r\n\r\n") {
            break;
        }
    }
    let mut headers = [httparse::EMPTY_HEADER; 64];
    let mut req = httparse::Request::new(&mut headers);
    if !req.parse(&buf).map_err(|_| 400u16)?.is_complete() {
        return Err(400);
    }
    let single = |key: &str| -> Http<Option<&str>> {
        let mut found = req
            .headers
            .iter()
            .filter(|h| h.name.eq_ignore_ascii_case(key));
        let Some(v) = found.next() else {
            return Ok(None);
        };
        if found.next().is_some() {
            return Err(400);
        }
        Ok(Some(
            std::str::from_utf8(v.value).map_err(|_| 400u16)?.trim(),
        ))
    };
    if !single("Host")?.is_some_and(|v| loopback(v, false))
        || single("Origin")?.is_some_and(|v| !loopback(v, true))
    {
        return Err(403);
    }
    if single("MCP-Protocol-Version")?.is_some_and(|v| !VERSIONS.contains(&v)) {
        return Err(400);
    }
    if req
        .path
        .unwrap_or("")
        .split('?')
        .next()
        .unwrap()
        .trim_end_matches('/')
        != "/mcp"
    {
        return Err(404);
    }
    if req.method != Some("POST") {
        return Err(405);
    }
    if !single("Content-Type")?.is_some_and(|v| {
        v.split(';')
            .next()
            .unwrap()
            .trim()
            .eq_ignore_ascii_case("application/json")
    }) {
        return Err(415);
    }
    let length = single("Content-Length")?;
    if let Some(transfer) = single("Transfer-Encoding")? {
        if !transfer.eq_ignore_ascii_case("chunked") || length.is_some() {
            return Err(400);
        }
        let mut body = Vec::new();
        let mut meta = Vec::new();
        loop {
            meta.clear();
            line(&mut r, &mut meta, &mut left)?;
            let digits = meta[..meta.len() - 2].split(|&b| b == b';').next().unwrap();
            if !digits.iter().all(|b| b.is_ascii_hexdigit()) {
                return Err(400);
            }
            let size = usize::from_str_radix(std::str::from_utf8(digits).map_err(|_| 400u16)?, 16)
                .map_err(|_| 400u16)?;
            if size > BODY_LIMIT - body.len() {
                return Err(413);
            }
            if size == 0 {
                loop {
                    meta.clear();
                    line(&mut r, &mut meta, &mut left)?;
                    if meta.len() == 2 {
                        return Ok(body);
                    }
                }
            }
            let start = body.len();
            body.resize(start + size, 0);
            r.read_exact(&mut body[start..]).map_err(|_| 400u16)?;
            let mut end = [0; 2];
            r.read_exact(&mut end).map_err(|_| 400u16)?;
            if &end != b"\r\n" {
                return Err(400);
            }
        }
    }
    let s = length.unwrap_or("0");
    if !s.bytes().all(|b| b.is_ascii_digit()) {
        return Err(400);
    }
    let n = s.parse::<usize>().map_err(|_| 400u16)?;
    if n > BODY_LIMIT {
        return Err(413);
    }
    let mut body = vec![0; n];
    r.read_exact(&mut body).map_err(|_| 400u16)?;
    Ok(body)
}

fn respond(stream: &mut TcpStream, status: u16, message: Option<Value>) -> io::Result<()> {
    let reason = match status {
        200 => "OK",
        202 => "Accepted",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        413 => "Payload Too Large",
        415 => "Unsupported Media Type",
        431 => "Request Header Fields Too Large",
        _ => "Service Unavailable",
    };
    let extra = if status == 405 { "Allow: POST\r\n" } else { "" };
    let data = if let Some(v) = message {
        serde_json::to_vec(&v)?
    } else {
        vec![]
    };
    write!(
        stream,
        "HTTP/1.1 {status} {reason}\r\n{extra}Content-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        data.len()
    )?;
    stream.write_all(&data)
}
struct Timed<'a>(&'a TcpStream, Instant);
impl Read for Timed<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let left = TIMEOUT
            .checked_sub(self.1.elapsed())
            .ok_or(io::ErrorKind::TimedOut)?;
        if left.is_zero() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        self.0.set_read_timeout(Some(left))?;
        self.0.read(buf)
    }
}
#[derive(Default)]
struct Connections {
    stopping: AtomicBool,
    reading: Mutex<HashMap<u64, TcpStream>>,
    count: std::sync::atomic::AtomicUsize,
}
struct Client(u64, Arc<Connections>);
impl Client {
    fn done_reading(&self) {
        self.1.reading.lock().unwrap().remove(&self.0);
    }
}
impl Drop for Client {
    fn drop(&mut self) {
        self.done_reading();
        self.1.count.fetch_sub(1, Ordering::Relaxed);
    }
}
fn serve(mut socket: TcpStream, client: Client, dispatch: Arc<Dispatch>) -> io::Result<()> {
    socket.set_write_timeout(Some(TIMEOUT))?;
    let body = request(BufReader::new(Timed(&socket, Instant::now())));
    client.done_reading();
    if client.1.stopping.load(Ordering::Acquire) {
        return Ok(());
    }
    let body = match body {
        Ok(b) => b,
        Err(status) => {
            respond(&mut socket, status, None)?;
            // A request body can arrive after its rejected headers. On
            // Windows a close with unread bytes can reset the connection
            // before the client sees our status. Send FIN first, then
            // discard in-flight bytes with strict time and length bounds.
            socket.shutdown(Shutdown::Write)?;
            let until = Instant::now() + Duration::from_millis(250);
            let mut left = BODY_LIMIT;
            let mut buf = [0; 4096];
            while left > 0 {
                let Some(remain) = until.checked_duration_since(Instant::now()) else {
                    break;
                };
                if remain.is_zero() {
                    break;
                }
                socket.set_read_timeout(Some(remain))?;
                let limit = left.min(buf.len());
                match socket.read(&mut buf[..limit]) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => left -= n,
                }
            }
            return Ok(());
        }
    };
    let Ok(message) = serde_json::from_slice::<Value>(&body) else {
        return respond(
            &mut socket,
            400,
            Some(error(&Value::Null, -32700, "Invalid JSON.")),
        );
    };
    let result = rpc(&message, dispatch.as_ref());
    respond(
        &mut socket,
        if result.is_some() { 200 } else { 202 },
        result,
    )
}
pub struct Server {
    addr: SocketAddr,
    clients: Arc<Connections>,
    listener: Option<JoinHandle<()>>,
}
impl Server {
    pub fn port(&self) -> u16 {
        self.addr.port()
    }
    pub fn start(
        port: u16,
        dispatch: impl Fn(&str, &Value) -> Result<Value> + Send + Sync + 'static,
    ) -> Result<Self> {
        let socket = TcpListener::bind(("127.0.0.1", port))?;
        let addr = socket.local_addr()?;
        let clients = Arc::new(Connections::default());
        let state = clients.clone();
        let dispatch: Arc<Dispatch> = Arc::new(dispatch);
        let listener = thread::Builder::new()
            .name("MCP accept".into())
            .spawn(move || {
                for (id, connection) in socket.incoming().enumerate() {
                    if state.stopping.load(Ordering::Acquire) {
                        break;
                    }
                    let Ok(stream) = connection else {
                        thread::sleep(Duration::from_millis(100));
                        continue;
                    };
                    if state.count.load(Ordering::Relaxed) >= MAX_CLIENTS {
                        continue;
                    }
                    let Ok(handle) = stream.try_clone() else {
                        continue;
                    };
                    state.count.fetch_add(1, Ordering::Relaxed);
                    state.reading.lock().unwrap().insert(id as u64, handle);
                    let client = Client(id as u64, state.clone());
                    let dispatch = dispatch.clone();
                    let _ = thread::Builder::new()
                        .name("MCP request".into())
                        .spawn(move || {
                            let _ = serve(stream, client, dispatch);
                        });
                }
            })?;
        Ok(Self {
            addr,
            clients,
            listener: Some(listener),
        })
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        self.clients.stopping.store(true, Ordering::Release);
        // Wake the blocking accept. Do not join a caller awaiting its own
        // set_app_setting reply from the window thread.
        let _ = TcpStream::connect_timeout(&self.addr, Duration::from_millis(500));
        if let Some(t) = self.listener.take() {
            let _ = t.join();
        }
        for stream in self.clients.reading.lock().unwrap().values() {
            let _ = stream.shutdown(Shutdown::Both);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn parse(frame: &str) -> Http<Vec<u8>> {
        let b = format!(
            "POST /mcp HTTP/1.1\r\nHost: localhost:39333\r\nContent-Type: application/json\r\n{frame}"
        );
        request(b.as_bytes())
    }
    #[test]
    fn framing() {
        assert_eq!(parse("Content-Length: 2\r\n\r\n{}").unwrap(), b"{}");
        for headers in [
            "Content-Length: -1",
            "Content-Length: nope",
            "Content-Length: 2\r\nContent-Length: 2",
            "Content-Length: 2\r\nTransfer-Encoding: chunked",
            "Content-Length: 10",
            "Transfer-Encoding: gzip",
        ] {
            assert_eq!(parse(&format!("{headers}\r\n\r\n{{}}")), Err(400));
        }
        assert_eq!(parse("Content-Length: 1048577\r\n\r\n"), Err(413));
        assert_eq!(
            parse("Transfer-Encoding: chunked\r\n\r\n3\r\n한\r\n3\r\n글\r\n0\r\n\r\n").unwrap(),
            "한글".as_bytes()
        );
    }
    #[test]
    fn loopback_only() {
        for origin in [
            "null",
            "https://attacker.example",
            "http://localhost.evil",
            "http://localhost@evil",
            "http://127.0.0.1:99999",
            "https://localhost/path",
        ] {
            assert_eq!(parse(&format!("Origin: {origin}\r\n\r\n")), Err(403));
        }
        assert_eq!(parse("MCP-Protocol-Version: 9999-01-01\r\n\r\n"), Err(400));
        assert!(parse("Origin: https://[::1]:8888\r\n\r\n").is_ok());
    }
    #[test]
    fn catalog_and_negotiation() {
        assert_eq!(TOOLS["tools"].as_array().unwrap().len(), 14);
        for (message, code) in [
            (json!([]), -32600),
            (
                json!({"jsonrpc":"2.0","id":1,"method":"ping","params":[]}),
                -32602,
            ),
            (json!({"jsonrpc":"2.0","id":"a","method":"unknown"}), -32601),
        ] {
            assert_eq!(
                rpc(&message, &|_, _| unreachable!()).unwrap()["error"]["code"],
                code
            )
        }
        assert!(
            rpc(
                &json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
                &|_, _| unreachable!()
            )
            .is_none()
        );
        let m = json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"unknown"}});
        assert_eq!(
            rpc(&m, &|_, _| unreachable!()).unwrap()["result"]["protocolVersion"],
            VERSIONS[2]
        );
    }
    #[test]
    fn stop_cancels_incomplete_and_allows_restart() {
        let server = Server::start(0, |_, _| unreachable!()).unwrap();
        let addr = server.addr;
        let mut socket = TcpStream::connect(addr).unwrap();
        socket.write_all(b"POST /mcp HTTP/1.1\r\n").unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(1)))
            .unwrap();
        drop(server);
        assert!(match socket.read(&mut [0]) {
            Ok(0) => true,
            Err(e) => matches!(
                e.kind(),
                io::ErrorKind::ConnectionReset | io::ErrorKind::ConnectionAborted
            ),
            _ => false,
        });
        let _server = Server::start(addr.port(), |_, _| unreachable!()).unwrap();
    }
}
