//! Serve Nulang Fabric to local NATS clients.
//!
//! `cargo run --release --example fabric_nats_gateway [127.0.0.1:4222]`
//!
//! The program listens on `nulang.>`, prints each message and answers requests.
//! Only loopback addresses are accepted: the gateway has no authentication.

use std::net::SocketAddr;
use std::time::Duration;

use nulang::runtime::Runtime;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let address: SocketAddr = std::env::args()
        .nth(1)
        .as_deref()
        .unwrap_or("127.0.0.1:4222")
        .parse()?;
    let mut runtime = Runtime::new();
    let bound = runtime.fabric_gateway_start(address)?;
    runtime.fabric_gateway_listen("nulang.>")?;
    println!("Fabric gateway listening on nats://{bound}");
    loop {
        if runtime.fabric_gateway_poll()? == 0 {
            std::thread::sleep(Duration::from_micros(200));
        }
        for message in runtime.fabric_gateway_take() {
            println!(
                "{}: {}",
                message.subject,
                String::from_utf8_lossy(&message.payload)
            );
            if let Some(reply) = &message.reply {
                runtime.fabric_publish_bytes(reply, None, b"received")?;
            }
        }
    }
}
