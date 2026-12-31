# Placing CLI workers on runtime shards

Run a Nulang bytecode program with `NULANG_SHARDS=16 nulang program.nula`
or use the same setting with a compiled `.nbc` artifact. Use
`NULANG_SHARDS=16 nulang --backend native program.nula` to compile the
startup code and worker behaviors to native code before execution.
Shard indices start at zero. Startup runs on shard 0. Each shard owns
one scheduler thread.

During top-level startup, `perform Shard.start(index, "Worker", "worker-3")`
creates a plain, non-persistent actor of the named type in the performing
module. Its arguments specify the target shard, the actor declaration, and
a unique name in this run. It returns an actor reference. An invalid index,
unavailable actor type, duplicate name, or call outside startup yields nil.
The actor starts with its declared state defaults and an empty authority
manifest. Ordinary `spawn` continues to place the actor on the calling shard.

Actors use `perform Shard.lookup("collector")` to find a named actor and send
a normal message. `Shard.current()` returns the executing shard index and
`Shard.count()` returns the number of shards. The schedulers drain cross-shard
replies as a group before the CLI exits.

`Shard.put_floats(name, array)` publishes a named snapshot of a `[Float]`
array and returns true on success. Names are write-once for the lifetime of
the runtime group. `Shard.get_floats(name)` allocates an independent array on
the caller's heap, or returns nil for a missing name. The runtime can share
matrix data this way while keeping mutable arrays on their owning shards.
Snapshots are scoped to this run. Durable behaviors cannot perform the
`Shard` effects.

```nula
actor Worker {
    behavior work(index: Int) {
        perform Test.assert(perform Shard.current() == index, "wrong shard")
        perform IO.print("worker " + perform Int.to_string(index))
    }
}

fn main() {
    let worker = perform Shard.start(3, "Worker", "worker-3")
    perform Test.assert(worker != nil, "worker placement failed")
    worker ! work(3)
}
```
