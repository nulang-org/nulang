use nulang_fabric::cache::{CacheStore, CacheValueView};
use nulang_fabric::resp::parse_command;

#[test]
fn standalone_cache_expiration_and_resp_parser() {
    let mut cache = CacheStore::new();
    cache.set_bytes(b"key", b"value", Some(10), 100).unwrap();
    assert_eq!(
        cache.get(b"key", 109),
        Some(CacheValueView::Bytes(b"value"))
    );
    assert_eq!(cache.get(b"key", 110), None);
    let frame = b"*1\r\n$4\r\nPING\r\n";
    assert_eq!(parse_command(frame).unwrap().unwrap().1, frame.len());
}

#[cfg(all(unix, feature = "cache-server"))]
#[test]
fn standalone_executable_serves_real_resp() {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::process::{Child, Command, Stdio};
    use std::time::Duration;

    struct Server(Child);
    impl Drop for Server {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    let address = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let mut server = Server(
        Command::new(env!("CARGO_BIN_EXE_nulang-fabric-server"))
            .args(["--bind", &address.to_string()])
            .stdout(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let stdout = server.0.stdout.take().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut line = String::new();
        let result = BufReader::new(stdout).read_line(&mut line);
        let _ = tx.send((result, line));
    });
    let (result, line) = rx
        .recv_timeout(Duration::from_secs(5))
        .expect("server ready");
    assert!(result.unwrap() > 0 && line.starts_with(&format!("READY {address} ")));
    let mut socket = TcpStream::connect_timeout(&address, Duration::from_secs(2)).unwrap();
    socket
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    socket.write_all(b"*1\r\n$4\r\nPING\r\n").unwrap();
    let mut reply = [0; 7];
    socket.read_exact(&mut reply).unwrap();
    assert_eq!(&reply, b"+PONG\r\n");
}
