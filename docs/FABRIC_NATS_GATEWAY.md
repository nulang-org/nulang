# Fabric NATS gateway

A small NATS core protocol server over Fabric subject matching, for programs on
the same machine.

```sh
cargo run --release --example fabric_nats_gateway   # 127.0.0.1:4222
nats --server nats://127.0.0.1:4222 request nulang.hello hi
```

## Using it from a program

Nothing listens until the program starts it, and it only does work when polled:

```rust,ignore
let address = runtime.fabric_gateway_start("127.0.0.1:4222".parse()?)?;
runtime.fabric_gateway_listen("orders.>")?;
loop {
    if runtime.fabric_gateway_poll()? == 0 {
        std::thread::sleep(Duration::from_micros(200));
    }
    for message in runtime.fabric_gateway_take() {
        if let Some(reply) = &message.reply {
            runtime.fabric_publish_bytes(reply, None, b"ok")?;
        }
    }
}
```

## Supported

`CONNECT` (`verbose`, `echo`), `PING`/`PONG`, `PUB` with reply subjects, `SUB`
with wildcards and queue groups, and `UNSUB` with a maximum.

Not supported: headers (`HPUB`, and so no "no responders" reply), authentication,
TLS, clustering and JetStream.

## Security

There is **no authentication**: any process on the machine, under any user, can
connect, read every subject and publish. Only loopback addresses are accepted.
Do not forward the port off the machine. A client is disconnected at the first
protocol error, so an HTTP request sent to the port does not get its body run as
commands.

## Limits

| Limit | Value |
| --- | --- |
| Connections | 64 |
| Subscriptions per connection | 1024 |
| Payload | 1 MiB |
| Control line | 4096 bytes |
| Unread output before a client is disconnected | 8 MiB |
| Messages waiting for `fabric_gateway_take` | 8 MiB, then dropped and counted |

## What it does not connect to

Gateway clients and actor subscriptions are separate: `fabric_publish` from
actors does not reach clients, and client messages do not reach actors. The
runtime keeps every heap value an actor receives until that actor exits, so
delivering network payloads to actors would let a client grow memory without
limit. Actor delivery needs the runtime to release message strings first. A host
program bridges the two with `fabric_gateway_take` and `fabric_publish_bytes`.

Streams are not exposed, and the gateway serves one runtime shard.
