# Load test

A simple manual load test for HoneyPorter (NFR-2). It checks that a connection flood neither crashes HoneyPorter nor grows its memory, threads or file descriptors, and that every accepted connection is logged.

## Procedure

Build HoneyPorter and the load test client (`examples/load_test.rs`, no extra dependencies):

```bash
cargo build --release
cargo build --release --example load_test
```

Start HoneyPorter on an unprivileged port with an empty configuration file, logging to a file:

```bash
: > /tmp/empty.toml
./target/release/honeyporter --config /tmp/empty.toml --port 23231 --log-file /tmp/load.log &
PID=$!
```

Run the load test: `load_test <host:port> [connections] [threads]` opens the given number of connections from parallel threads and waits for each one to be closed by the server.

```bash
./target/release/examples/load_test 127.0.0.1:23231 100000 50
```

While and after it runs, check:

```bash
ps -o rss= -p $PID                        # resident memory in KiB
ls /proc/$PID/task | wc -l                # threads
ls /proc/$PID/fd | wc -l                  # open file descriptors
ss -tan state time-wait | wc -l           # sockets in TIME_WAIT (system-wide)
nstat -az TcpExtListenOverflows TcpExtTCPTimeWaitOverflow   # kernel counters since boot
grep -c ' CONN ' /tmp/load.log            # must equal the number of completed connections
```

Stop HoneyPorter with `kill -TERM $PID`; it must exit with code 0.

## Expected results

- Memory, threads and file descriptors stay (almost) constant: HoneyPorter creates no task and keeps no state per connection, and log lines go through a bounded queue (FR-16).
- The number of `CONN` lines equals the number of connections.
- No `WARN` or `ERROR` lines.

## Results

2026-12-02, release build, Linux 7.2 (Debian), loopback, log file on local disk:

| Run | Connections | Rate | Failed (client) | `CONN` lines | RSS before → after | Threads | FDs | `TIME_WAIT` after |
|---|---|---|---|---|---|---|---|---|
| 1 port, 50 threads, log file | 100 000 | 33 000/s | 0 | 100 000 | 4.5 → 4.6 MB | 10 → 10 | 11 → 11 | 14 110 |
| 2 ports, 2 × 200 threads, stdout to file | 400 000 | 32 600/s | 93 (read timeout) | 400 000 | → 4.9 MB | 10 | 11 | 28 199 |

In the second run, the listen backlog overflowed at times (`TcpExtListenOverflows`): the kernel then drops the final ACK of the handshake and the connection is accepted later, after the client retransmits. 93 clients gave up after their 5 s read timeout, but all 400 000 connections were accepted and logged. A real attacker retries anyway (see FR-16). Therefore the listen backlog stays at `tokio`'s default of 1024 (NFR-2a).

## Connections reset before they are accepted

Checked manually on 2026-12-02 (accept stalled with `prlimit`, client closed with `SO_LINGER = 0`, i.e. sent a RST, before HoneyPorter accepted the connection):

- A connection whose handshake was completed is logged even if the client resets it before `accept`: Linux keeps the reset socket in the accept queue and `accept` returns it with the peer address (only `getpeername` would fail afterwards, which HoneyPorter does not use).
- Not logged: a reset before the handshake is complete (SYN scans, FR-12), and a reset while the listen backlog is full (the kernel dropped the client's final ACK, so no connection exists on the server side yet). The latter only happens during a flood, whose other connections are logged anyway.

## Notes on `TIME_WAIT`

HoneyPorter closes every connection first, so the server side of each connection stays in `TIME_WAIT` for 60 s. This costs only kernel memory (no file descriptor, nothing in honeyporter):

- Connections from a single client address are bounded by its ephemeral ports: a new connection on the same address/port pair reuses the old `TIME_WAIT` entry. In the test, this was about 14 100 entries per client address and server port (about half of the ephemeral port range, as Linux prefers even ports for `connect()`).
- Connections from many addresses are bounded by `net.ipv4.tcp_max_tw_buckets` (262 144 on the test machine). Beyond that, the kernel closes further connections without `TIME_WAIT` and counts them in `TcpExtTCPTimeWaitOverflow` (log message "time wait bucket table overflow"); this is harmless.

Result: `TIME_WAIT` is no problem for HoneyPorter; closing with RST instead of FIN (`SO_LINGER = 0`) is not needed. Closing without sending anything is tracked in #25.
