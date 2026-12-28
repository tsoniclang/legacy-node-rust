# Low-level design of node: on Rust

## 1. Common form

The [HLD](HLD.md) selects the Rust operations on Linux x64 and macOS
arm64. [Part 16](https://github.com/tsoniclang/tsonic/blob/main/spec/current/lld/16-our-libraries.md)
defines installation and [the common design](https://github.com/tsoniclang/node-js/blob/main/docs/design.md)
defines the public contract. Keep argument checks, portable algorithms,
event order and overload selection in Tsonic. Implement only the host
operation described by a native declaration. Keep target differences in
[differences.md](differences.md).

## 2. Module map

Resolve the import following `node:` to the corresponding entry below.
Only these paths are public. The manifest lists the internal names.
The contract and client directories in each row belong to node-js.
The module owns the companion files below its entry. Private `system`,
`text` and `intl` supply host and value operations, `streams` supplies
portable I/O and `network` supplies common transport. The performance
clock backs `perf_hooks`. None of these private modules adds an import.

| Layer | Public files | Responsibility | Contract | Clients |
| --- | --- | --- | --- | --- |
| values | `src/assert/strict.ts`, `src/assert.ts` | Compare values, throw assertion errors and check async failures in Tsonic. | [assert](https://github.com/tsoniclang/node-js/blob/main/docs/host/assert.md) | `contract/cases/assert` |
| values | `src/path/posix.ts`, `src/path/win32.ts`, `src/path.ts` | Apply the selected POSIX or Windows lexical rules. Read the live working directory only when resolving a relative path. | [path](https://github.com/tsoniclang/node-js/blob/main/docs/host/path.md) | `contract/cases/path` |
| values | `src/os.ts` | Publish host snapshots, interface addresses, CPU information and constants. | [os](https://github.com/tsoniclang/node-js/blob/main/docs/host/os.md) | `contract/cases/os` |
| values | `src/buffer.ts` | Check lengths and ranges before converting or copying bytes. | [buffer](https://github.com/tsoniclang/node-js/blob/main/docs/io/buffer.md) | `contract/cases/buffer` |
| values | `src/string_decoder.ts` | Keep incomplete input on the decoder between writes. | [string_decoder](https://github.com/tsoniclang/node-js/blob/main/docs/io/string_decoder.md) | `contract/cases/string_decoder` |
| delivery | `src/timers/promises.ts`, `src/timers.ts` | Schedule turns, deadlines and interval ticks on the program loop. | [timers](https://github.com/tsoniclang/node-js/blob/main/docs/io/timers.md) | `contract/cases/timers` |
| delivery | `src/events.ts` | Dispatch a registration snapshot in order and recheck membership before each call. | [events](https://github.com/tsoniclang/node-js/blob/main/docs/io/events.md) | `contract/cases/events` |
| delivery | `src/stream/consumers.ts`, `src/stream/promises.ts`, `src/stream.ts` | Share portable queues, watermarks, transforms and completion across all stream entry points. | [stream](https://github.com/tsoniclang/node-js/blob/main/docs/io/stream.md) | `contract/cases/stream` |
| services | `src/zlib.ts` | Bound each compression step and count output before appending a block. | [zlib](https://github.com/tsoniclang/node-js/blob/main/docs/io/zlib.md) | `contract/cases/zlib` |
| services | `src/fs/promises.ts`, `src/fs.ts` | Use the same host file operations for direct calls and jobs with owned inputs. | [fs](https://github.com/tsoniclang/node-js/blob/main/docs/io/fs.md) | `contract/cases/fs` |
| services | `src/process.ts` | Expose the program argument vector, environment, hooks, descriptors, status and measurements. | [process](https://github.com/tsoniclang/node-js/blob/main/docs/host/process.md) | `contract/cases/process` |
| services | `src/child_process.ts` | Launch once and hand each pipe to either its collector or its stream. | [child_process](https://github.com/tsoniclang/node-js/blob/main/docs/host/child_process.md) | `contract/cases/child_process` |
| services | `src/worker_threads.ts` | Send worker data and ordered messages over the inherited Unix socket. | [worker_threads](https://github.com/tsoniclang/node-js/blob/main/docs/host/worker_threads.md) | `contract/cases/worker_threads` |
| services | `src/tty.ts` | Use the standard descriptor and restore terminal settings on exit. | [tty](https://github.com/tsoniclang/node-js/blob/main/docs/io/tty.md) | `contract/cases/tty` |
| services | `src/readline.ts`, `src/readline/promises.ts` | Edit Unicode input, track display columns and retain bounded history. | [readline](https://github.com/tsoniclang/node-js/blob/main/docs/io/readline.md) | `contract/cases/readline` |
| services | `src/util.ts` | Keep portable formatting and conversion separate from the incremental legacy decoder. | [util](https://github.com/tsoniclang/node-js/blob/main/docs/host/util.md) | `contract/cases/util` |
| services | `src/perf_hooks.ts` | Measure monotonic time, dispatcher activity and delayed timer samples. | [perf_hooks](https://github.com/tsoniclang/node-js/blob/main/docs/host/perf_hooks.md) | `contract/cases/perf_hooks` |
| services | `src/console.ts` | Store counters, group depth and timings on the selected console. | [console](https://github.com/tsoniclang/node-js/blob/main/docs/host/console.md) | `contract/cases/console` |
| services | `src/crypto.ts` | Validate inputs and preserve the operation state across handle copies. | [crypto](https://github.com/tsoniclang/node-js/blob/main/docs/host/crypto.md) | `contract/cases/crypto` |
| services | `src/url.ts` | Parse in Tsonic and convert international host names in the provider. Update attached parameters in place. | [url](https://github.com/tsoniclang/node-js/blob/main/docs/host/url.md) | `contract/cases/url` |
| services | `src/querystring.ts` | Apply the legacy query escaping and repeated-key rules in Tsonic. | [querystring](https://github.com/tsoniclang/node-js/blob/main/docs/host/querystring.md) | `contract/cases/querystring` |
| network | `src/net.ts` | Select and retry addresses, then drive nonblocking reads and writes. | [net](https://github.com/tsoniclang/node-js/blob/main/docs/net/net.md) | `contract/cases/net` |
| network | `src/dns.ts`, `src/dns/promises.ts` | Separate system name lookup from resolver queries for individual record types. | [dns](https://github.com/tsoniclang/node-js/blob/main/docs/net/dns.md) | `contract/cases/dns` |
| network | `src/dgram.ts` | Keep the bound socket when changing its datagram peer. | [dgram](https://github.com/tsoniclang/node-js/blob/main/docs/net/dgram.md) | `contract/cases/dgram` |
| network | `src/tls.ts` | Run the handshake before publishing peer metadata and the selected protocol. | [tls](https://github.com/tsoniclang/node-js/blob/main/docs/net/tls.md) | `contract/cases/tls` |
| network | `src/http.ts` | Parse and frame HTTP/1 messages and manage connection leases. | [http](https://github.com/tsoniclang/node-js/blob/main/docs/net/http.md) | `contract/cases/http` |
| network | `src/https.ts` | Use the HTTP path with TLS and partition reuse by the secure options. | [https](https://github.com/tsoniclang/node-js/blob/main/docs/net/https.md) | `contract/cases/https` |
| network | `src/http2.ts` | Supply ordered frame events and let the portable driver grant stream credit. | [http2](https://github.com/tsoniclang/node-js/blob/main/docs/net/http2.md) | `contract/cases/http2` |

### Structure check

Run `npm run check:structure`. Compare every shared Rust networking file
with the globals-rust tree at its recorded revision, including the file
set itself. A source stem, directory and rules of the same name count
as one unit. Exempt public entry names at the root. Limit each subject
to 20 units, each source file to 600 lines and each native function to
60 lines.

### Fixed inputs

Keep the original signatures of the portable child, DNS, metadata,
process, OS, TLS and URL constructors. Keep the seven fixed wide native
signatures in the HLD. They are the Darwin stream creation call and
receiver, the two nghttp2 submissions for headers and GOAWAY and the
three callbacks for headers, data and body reads. They follow the C ABI.

### Source and test inventory

The `node-mojo` entry in [form.json](../form.json) lists every portable
source and rules file taken unchanged from that revision. The tables
below assign the remaining files to their module or test group. A native
file shared with the globals package has one row here. Its second pin
specifies the revision to compare, without assigning another owner.

Compare the portable paths plus all inventory rows with the full files
under `src/` and `test/` in both directions. Reject missing, additional
and duplicate entries. Exclude generated build directories. Check each
pin against its exact revision, independently of the current checkout.

#### Native sources

| File | Responsibility |
| --- | --- |
| `src/buffer.rs` | Check lengths, encode bytes and transcode text. |
| `src/child_process/launch.rs` | Configure descriptors and spawn the child without mutating the parent. |
| `src/child_process/pump.rs` | Poll child input, both output pipes, exit and the capture deadline together. |
| `src/child_process/system.rs` | Prepare the child plan, transfer pipes and observe exit. |
| `src/console/state.rs` | Retain the default console state on the program thread. |
| `src/crypto/hash.rs` | Update and finalize hashes and keyed digests. |
| `src/crypto/kdf.rs` | Validate derivation parameters and run direct and asynchronous jobs. |
| `src/crypto/keys.rs` | Import, generate and export keys and perform key agreement. |
| `src/crypto/native.rs` | Bind digest, key and random operations to the portable API. |
| `src/crypto/state.rs` | Hold mutable operation state and enforce finalization. |
| `src/crypto/transform.rs` | Accept cipher input, additional data, tags and final blocks. |
| `src/dns/native.rs` | Own resolver settings, queries and independent answer records. |
| `src/events/registry.rs` | Register program hooks and recheck live listeners during delivery. |
| `src/events/signals.rs` | Post signal notifications to the program loop and retire the last registration. |
| `src/events/transport.rs` | Refresh or cancel a scheduled turn and deliver uncaught failures. |
| `src/events/wake.rs` | Wake pending waiters when a portable event changes state. |
| `src/events/warning.rs` | Queue and flush process warnings. |
| `src/fs.rs` | Read paths, metadata and directory entries and perform synchronous file operations. |
| `src/fs/copy.rs` | Check entry identity, link policy and source kind before copying. |
| `src/fs/handle.rs` | Own an open file and coordinate positioned and sequential jobs. |
| `src/fs/inotify.rs` | Open watches, report queued names and wake pending readers on close. |
| `src/fs/promises.rs` | Transfer inputs to asynchronous file operations and publish results. |
| `src/fs/watch_linux.rs` | Register inotify watches and follow recursive directory changes. |
| `src/fs/watch_macos.rs` | Deliver file vnode and directory FSEvents notifications to the loop. |
| `src/http/clock.rs` | Cache the UTC response date for the current second. |
| `src/http/pool.rs` | Track active sockets and idle connections by agent generation. |
| `src/http2/engine.rs` | Own the session, submit frames and transfer queued events. |
| `src/http2/frames.rs` | Copy borrowed header and data fields and retain outgoing body providers. |
| `src/intl/icu.rs` | Supply the program's internationalization handle. |
| `src/native.rs` | Select crate modules by source path and Cargo feature. |
| `src/net/options.rs` | Hold the address-family preference and connection attempt limit. |
| `src/network/address.rs` | Convert socket addresses and ports without losing the address family. |
| `src/network/context.rs` | Build TLS contexts and enforce protocol and certificate policies. |
| `src/network/framing.rs` | Find the contiguous ASCII prefix of a byte span. |
| `src/network/pool.rs` | Select eligible idle connections, enforce limits and expire or close entries. |
| `src/network/socket.rs` | Own descriptors and perform nonblocking stream and datagram operations. |
| `src/network/tls.rs` | Own negotiated sessions, handle the handshake and transfer encrypted traffic. |
| `src/os.rs` | Obtain processor, memory, user and interface information. |
| `src/perf_hooks/samples.rs` | Read utilization and maintain delay samples. |
| `src/performance/clock.rs` | Expose the program clock, observer registrations and timeline. |
| `src/process.rs` | Expose argument, environment and exit state to the program. |
| `src/process/cgroup.rs` | Resolve the Linux memory controller and visible ancestor limits. |
| `src/process/metrics.rs` | Sample CPU, memory, process age and resource counters. |
| `src/process/native.rs` | Adapt standard descriptors, terminal status and output. |
| `src/readline/platform.rs` | Bind the line editor and terminal column measurements. |
| `src/stream.rs` | Read and change default watermarks. |
| `src/stream/native.rs` | Give each adoption its own read, pause and close state. |
| `src/string_decoder.rs` | Decode complete spans and retain an unfinished sequence. |
| `src/system/context.rs` | Read the working directory, environment and worker context. |
| `src/system/environment.rs` | Synchronize environment access and produce child snapshots. |
| `src/system/errno.rs` | Map numeric errors to stable names for the public modules. |
| `src/system/host.rs` | Expose host selection, error names and signal constants. |
| `src/system/macos.rs` | Read Darwin clocks, task and virtual memory statistics. |
| `src/text/base64.rs` | Convert byte arrays to and from base64. |
| `src/text/join.rs` | Join byte spans with checked lengths. |
| `src/timers.rs` | Arm, refresh and cancel program callbacks. |
| `src/timers/handles.rs` | Share timer registration, cancellation and reference state. |
| `src/timers/tokens.rs` | Bind public timeout and immediate handles to their registrations. |
| `src/timers/wait.rs` | Deliver one-shot waits and count pending interval ticks. |
| `src/tls.rs` | Report negotiated protocol, cipher and peer certificate data. |
| `src/tls/handles.rs` | Retain prepared secure contexts. |
| `src/url/host.rs` | Convert host labels between ASCII and Unicode. |
| `src/url/params.rs` | Maintain URL fields and the attached parameter sequence. |
| `src/util/decoder.rs` | Preserve state while decoding legacy encodings. |
| `src/util/labels.ts` | Declare the decoder's canonical label lookup. |
| `src/util/labels.rules.json` | Describe the fallible lookup on the program thread. |
| `src/util/labels.rs` | Resolve legacy labels with encoding_rs and test the two additional encodings and rejected labels. |
| `src/worker_threads/frames.rs` | Frame messages and track descriptor positions in buffered data. |
| `src/worker_threads/native.rs` | Create ports, expose parent data and register broadcast channels. |
| `src/zlib/deflate.rs` | Own the zlib state for deflate, inflate and dictionaries. |
| `src/zlib/filters.rs` | Drive bounded Brotli and Zstandard operations. |
| `src/zlib/native.rs` | Select the codec and connect synchronous and worker steps. |

#### Test files

| File | Responsibility |
| --- | --- |
| `test/cost/http.rs` | Measure native HTTP processing against the paired client. |
| `test/cost/node.rs` | Measure native Node operations against the paired client. |
| `test/network/http.ts` | Check HTTP message parsing against a socket peer. |
| `test/network/https.ts` | Check secure requests and client certificate identities. |
| `test/network/identities.mjs` | Prepare the certificate fixtures for HTTPS peers. |
| `test/network/pressure.ts` | Exercise delayed consumption and socket backpressure. |
| `test/network/tls.ts` | Check handshake behavior and encrypted reads and writes. |
| `test/platform/crypto-release.out` | Expected output for `crypto-release.ts`. |
| `test/platform/crypto-release.ts` | Check release during key generation and digest derivation. |
| `test/platform/emitter-release.out` | Expected output for `emitter-release.ts`. |
| `test/platform/emitter-release.ts` | End pending listener waits and release their registrations. |
| `test/platform/files.out` | Expected output for `files.ts`. |
| `test/platform/files.ts` | Compare file access through synchronous and promise paths. |
| `test/platform/handshake-release.out` | Expected output for `handshake-release.ts`. |
| `test/platform/handshake-release.ts` | Release a connection during a pending handshake. |
| `test/platform/http2.out` | Expected output for `http2.ts`. |
| `test/platform/http2.ts` | Check session and stream interactions against a local peer. |
| `test/platform/process-events.out` | Expected output for `process-events.ts`. |
| `test/platform/process-events.ts` | Check warning, failure and exit hook ordering. |
| `test/platform/response-release.out` | Expected output for `response-release.ts`. |
| `test/platform/response-release.ts` | Exercise a released HTTP response with a live peer. |
| `test/platform/socket-lifetime.out` | Expected output for `socket-lifetime.ts`. |
| `test/platform/socket-lifetime.ts` | Observe socket lifetime across pending events. |
| `test/platform/socket-release.out` | Expected output for `socket-release.ts`. |
| `test/platform/socket-release.ts` | Release sockets during pending operations. |
| `test/platform/stream-release.out` | Expected output for `stream-release.ts`. |
| `test/platform/stream-release.ts` | Check stream shutdown and pending transform operations. |
| `test/platform/timer-release.out` | Expected output for `timer-release.ts`. |
| `test/platform/timer-release.ts` | Release an outstanding timer wait. |
| `test/architecture/native/approved.tsv` | Record exact source approvals and their reasons. |
| `test/architecture/native/remaining.tsv` | Freeze the unapproved source inventory. |
| `test/architecture/structure.mjs` | Verify the file inventory, pins, module units and source limits. |

## 3. Native rules

`src/native.rs` is the crate root. Associate declarations and adjacent
`.rules.json` by source stem. Link the reached operation to its Rust
module and required Cargo feature under the Rust target's installed
crate rules. The default feature set is empty. Reject a missing required
feature at the reached declaration with `RUST_LINK`. An unused declaration
must not cause an unrelated library to be linked.

Borrow inputs for the call. Copy paths and transfer bytes before sending
a job to a worker. A handle clone refers to the original state. Preserve
identity and finalization across clones. Return recoverable errors through
`Result` with operation, host code and relevant path. Test retryable socket
errors before mapping through the common errno names. Keep ABI calls
narrow, document every unsafe access, validate the returned length and
status before exposing initialized output, and contain unwinding inside
a native callback.

## 4. Operations and failures

### Delivery, timers and program state

Keep callbacks on the program thread. Snapshot listener IDs and look
each up on delivery. A removed listener cannot run from the snapshot.
A pending turn owns its callback until cancellation or the start of
delivery. Refresh arms the turn once. Count each undelivered interval
tick. Timer reference state alone cannot extend program lifetime.

A signal handler writes a notification to a nonblocking socket. Reuse the
reader if a new registration precedes its observation of an empty table.
Restore the old disposition on last removal. Retain per-console
counters, timers and indentation across copies.

Read the host environment until the first successful change. Under the
environment lock, initialize and update one table for later lookups,
children and executable search. Leave the process environment untouched.
Prepend the executable to the original arguments. Query live interfaces
only. On Linux prefer MemAvailable and fall back to sysinfo.

### Values and files

Keep the four portable encodings in text. For older encodings the same
encoding_rs registry that supplies the Rust decoder resolves the label.
Exclude the replacement decoder. Return the standard lower-case name,
including `iso-8859-16` and `x-user-defined`. A rejected label keeps its
original text in double quotes in `ERR_ENCODING_NOT_SUPPORTED`.
Preserve partial input between decoder calls. Use the portable URL parser
and nontransitional UTS 46 without DNS length checks. URL assignment
updates the existing parameter handle and clears its changed flag.
Both path dialects retain their lexical rules regardless of host.

Direct and promised operations use the same file primitives. A pending
job retains an Arc to the open file. Closing forbids new jobs. A positioned
request leaves the shared cursor unchanged. Sort names and kinds
together. For negative time inputs take one current millisecond sample.
Check source type and both identities under the selected link policy
before replacing a destination. Remove directory entries without
following symlinks.

Keep a watch on the selected entry. Use inotify on Linux and register
descendant directories for recursion. Darwin uses vnode events for
individual files and FSEvents for directories. Wake the program through
the inbox socket and drain the dispatch queue before freeing its inbox.
Interrupt readiness before closing the descriptor.

Each stream adoption owns independent pause and close flags. Wait for
open before consuming the first task slot. Enforce an inclusive end even
without a start. Detach only the selected wait. Only the owning adoption
closes a file. Standard descriptors accept partial lines and stay open.

### Processes and workers

Pass the environment snapshot to `Command`. Monitor exit with a Linux
pidfd or Darwin process event. Poll both output streams, input, exit and
the same deadline through collection. EOF retires an automatic reader.
On overflow or timeout interrupt the collector's reads and close only
its pipes. Reap the direct child without waiting for inherited writers.

A worker inherits one socket endpoint, with initial data before user
messages. Read one tag and a little-endian uint32 length, then exactly
one frame. For a transfer attach the endpoint first and at most 253
descriptors in total to the initial byte. Carry the unread input, unsent
output and descriptor positions as counted sections before the payload.
A position of `0xffffffff` selects input. Check that output offsets are
ordered and in range. Preserve the current payload through dispatch.
Keep duplicates until the first successful send. Only acceptance stops
the old endpoint and interrupts both waits. Resume pending output before
sending new data. On Darwin retain the sent descriptors until the receipt
pipe reaches EOF. The receipt watch must not keep the program alive.

### Name resolution and transport

Run host lookups on the worker pool. Snapshot each resolver query into
one c-ares channel. Race readiness, deadline and cancellation. Record
`ECANCELLED` and wake the owner before it releases waits, channel and
answer. Transfer complete records back to Tsonic.

Use nonblocking sockets for TCP, Unix streams and datagrams. A relative
Unix listener retains its parent directory across working-directory
changes. The runtime owns readiness. Portable code owns retries,
backpressure, events and shutdown. Bind negotiated peer data to the TLS
session. Defer user selection outside the native ClientHello callback.

Register one loop-end action for both global HTTP agents on their first
use within the loop. Mark each lease with the agent generation. Untrack
the socket at completion. Only a reusable socket from the current
generation can enter the idle pool. Include credential digests in HTTPS
reuse keys. Destroy closes active and idle sockets and advances the
generation. Cache the formatted UTC date per thread and second.

Keep the HTTP/2 callback context until session release. Copy borrowed
fields and data into ordered events. Transfer each event's vector once.
Return connection credit on processing and stream credit on consumption.
Retain a submitted body through the last read callback or stream close.

### Stateful operations

Preserve streaming digest and cipher state through updates. Reject odd
hex updates before changing signing state. Apply the key at finalization.
Require the authentication tag for authenticated decryption. Even a
failed finalization consumes the handle. Distinguish verification
mismatch from native failure. Derivation jobs apply the same restrictions
as direct calls. Complete both key exports before publishing a pair.

Each codec produces one bounded output block per worker turn. Check
`maxOutputLength` before collecting every block. The editor retains UTF-8
state, cursor and bounded history. Measure delay with loop timers and
utilization against the runtime idle clock.

## 5. Native dependencies

Build with Rust 1.98.1, edition 2024 and the selected Tsonic runtime.
Use rustix when it provides the required Unix ownership and flags,
libc for the remaining ABI and errno for host errors. Select the optional
dependencies in [Cargo.toml](../Cargo.toml) as follows.

| Reached operation | Feature and supplier |
| --- | --- |
| International URL labels | `url` uses idna. URL parsing from another module reaches this feature too. |
| Legacy text or line editing | `util` uses encoding_rs. `readline` adds unicode-width. |
| DNS records and datagrams | `dns` uses bundled c-ares built by CMake. `dns` and `dgram` enable `sockets` with socket2. |
| Stream connections | `net` selects `tls` with socket2, OpenSSL 3, openssl-sys and foreign-types. |
| HTTP | `http` adds httpdate to TLS. `https` adds `crypto` for credential digests. |
| HTTP/2 | `http2` selects `http` and cc for the bundled nghttp2 sources. |
| Cryptographic operations | `crypto` uses OpenSSL 3 and zeroize for owned secret buffers. |
| Compression | `zlib` selects libz-sys, brotli and zstd-safe. |
| Worker ports | `worker_threads` enables the port implementation using rustix. |

`native/prepare.mjs` verifies the nghttp2 1.72.0 archive against the
shared checksum and stages only lib and COPYING. Check the header and
licence before replacing prepared inputs. `build.rs` uses the host C
compiler to build the static library with hidden symbols only for
`http2`. Cargo must not fetch nghttp2 or select another system version.

## 6. Tests

### Source and dependency checks

Use the shared source check in `libs/test/architecture/native.mjs`.
Run `npm run check:native` with the libraries repository next to this
one or set `TSONIC_LIBS` to that checkout. Freeze unapproved content by
digest and line count. Never admit a new entry in the replacement list.
The publication check rejects remaining files shipped by this package.

Run the native source check from the architecture test. Inventory tracked
and unignored new files across the repository, including tests. Compare
each C#, Rust and Mojo source against one of two disjoint lists under
`test/architecture/native/`. The approved list starts empty. A future
entry must name its exact file, purpose, reason ets cannot implement it
and the recorded approval of all three core reviewers. The replacement
list records the existing paths and line counts. It can only shrink.
Check it against the base revision so a new path or a raised limit cannot
pass by being added to the list. Require the recorded count to match the
file. Report missing, unexpected and changed files. Reject handwritten C.
Compiler output in ignored build directories is outside the inventory.

List the direct and indirect dependencies of each shipping configuration.
Check package identity, provenance and resolved version against the
approved graph, including native artifacts outside the package manager.
An unrecognized dependency or missing evidence fails verification.

### Contract checks

Run the installed node-js clients for every row. Compare output, failure
codes and completion. Run the local `test/platform` programs against their
paired output and use independent peers in `test/network`. Include a
negative feature selection and a minimal lexical path client. Check the
inventory and source pins separately from execution.

### Native controls

Exercise the native unit tests with the required Cargo features on both
supported hosts. Include pending teardown, interrupted operations, shared
file cursors and connection expiry. Treat a stalled wait as a failure.

### Paired measurements

Use `test/cost` with the same inputs and completion point as the portable
client. Record generated client size separately from library and runtime
sources. A measurement cannot replace a contract test.

## Native service lifetime

The program loop owns registrations, pending callbacks and readiness.
Keep per-thread services live through shutdown. Retire waits and close
global agents before destroying thread-local state. A job may hold its
owned inputs through completion, never a borrowed caller buffer.

## Native resource lifetime

Use a typed owner with `Drop` at acquisition. Release each resource
once after its last valid use. Keep the context of a registered callback
alive through its last return. Closing a public handle prevents new
operations even when an existing job still owns a native reference.
