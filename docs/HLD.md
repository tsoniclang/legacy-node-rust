# node-rust

## Rules for the native source transition

Use one source in ets for runtime and library operations with the same
contract. Compile it to each target and use the target's own operations
where they meet the contract. Share a Rust host operation only after
individual approval when the target lacks it. Exclude TLS transport.
Keep plain HTTP and reject a secure transport before connecting, including
after a redirect. The error is `ERR_TLS_UNAVAILABLE: TLS is not part of the library`.

Descriptions of existing handwritten providers below record the migration
baseline. They grant no approval for additional native code. Retire these
providers as their checked replacements pass behavior and cost comparisons.
Only project code and target-owner dependencies are admissible. Review
indirect dependencies individually. No new C implementation or binding is
permitted. Every handwritten C#, Rust or Mojo file and function needs
explicit core approval, including tests.

The [common contract](https://github.com/tsoniclang/node-js/blob/main/docs/scope.md) defines the public modules. The Rust package takes its Tsonic sources and native facts from node-mojo. The form manifest identifies the source revision and the files reused unchanged. The package is under development.

## Responsibilities

Tsonic owns argument validation, overloads, subscriptions and portable algorithms. Rust 1.98.1 edition 2024 provides the native operations on Linux x64 and macOS on Apple silicon. Part 6 of the Rust target design defines the installed crate boundary. Each declaration has an adjacent rules file. The crate root selects native modules by path. Recoverable failures cross the boundary as Result. A handle clone must refer to the same state. Callbacks stay on the program thread.

## Host operations

Paths use the shared lexical rules, including Windows paths on Unix. Only the working directory and environment require host access. Network snapshots include interfaces that are up and running. Linux free memory uses MemAvailable with sysinfo as the fallback. File operations use std::fs and Unix metadata. Negative file times select one shared current timestamp at millisecond precision. Errors identify the path. Directory removal inspects links without following them. Copying checks both identities under the same link policy and validates the source kind before replacing any destination. An inclusive stream end limits bytes independently of positioned reads. Borrowed argument slices and mutable lists of system names use runtime Text directly. One signal reader remains active until it observes an empty listener table. A new listener arriving before that observation reuses the reader. The executable precedes the original argument vector. Standard streams write directly to their descriptors, including partial lines. An automatic child reader releases its owned pipe at EOF.

Use libc (MIT or Apache-2.0) for Unix operations absent from std. Each unsafe call documents the lifetime and validity of its inputs.

## Timers

The loop owns registrations. Handles share cancellation and reference state. A referenced timer alone does not keep the program alive. Intervals count undelivered ticks. The timer handle implementation is pinned to globals-rust.

The loop holds each pending source callback in a dormant turn. Refresh arms it once. Cancellation releases it immediately, and completion retires it before the call.

## Streams and file handles

The source of a stream owns the file or a reference to a standard descriptor. Each adoption has its own pause and close flags. Detaching ends a single wait. Only the owning adoption closes the descriptor. A pending open completes before the first pull takes its task slot. Only the program thread changes stream state. A file job on the runtime pool owns its bytes and an Arc to the file. Closing the handle prevents new jobs. Jobs already using the file keep it alive through completion. Positional reads and writes do not change the common file offset.

File promises and synchronous operations share the same Rust operations. A job copies borrowed paths before leaving the program thread. Directory listings use the same sort order for names and kinds. The watch implementation receives kernel events on each host.

## Process environment

system/environment.rs owns the environment for every library thread. Reads use std::env until the first successful mutation. That operation initializes a process-wide locked table from the host. All subsequent reads, child environments and executable path lookups use the table. No thread mutates the native environment.

## Program hooks

One dispatcher per program hook takes a snapshot of listener IDs and looks each up again before calling it. Detachment removes the registration immediately. Callback storage stays on the registering thread. Signal handlers only notify the program through a nonblocking Unix socket. The program restores each previous disposition after its last subscription. Each console holds counters, timers and depth in shared thread-local state.

## File notifications

Linux registers one inotify queue per watch and follows descendant directories for recursive watches. macOS uses kqueue vnode notifications for individual files and FSEvents for directories. A serial dispatch queue copies directory events to an inbox and wakes the program thread through a socket. The queue drains before the inbox is freed. Closing a watch interrupts a pending readiness wait before releasing its descriptor.

## URLs

The pinned Tsonic parser owns URL syntax. The host converter uses the idna crate (MIT or Apache-2.0) for nontransitional UTS 46 processing without DNS length checks. The Rust handles keep URL fields and parameter entries as runtime text. Constructors take ownership of supplied lists and fields, and getters clone the shared text handles. The Node wrapper retains its parameter handle across URL assignment. Replacing a query refreshes that handle and clears its mutation flag.

The idna adapter uses ICU4X data and libraries under Unicode-3.0. Only the url feature includes this converter. The shared ICU handle retains per-thread identity independently of URL support. HTTP servers need only http. Calls that parse URL strings also reach url. The util feature selects encoding_rs for TextDecoder. The readline feature selects encoding_rs and unicode-width. Buffer and StringDecoder use their own codecs.

## DNS

The c-ares crate (MIT) selects bundled c-ares through c-ares-sys (MIT).
Cargo invokes CMake for the static C library. This avoids discovering a
host library that lacks the 1.34 record API. The C library (MIT) owns
packets, retry policy and record parsing. Each query snapshots resolver options in a private channel. The shared Tsonic wait races its sockets, deadline and cancellation. Cancellation records ECANCELLED and wakes the owner. Only after the owner releases pending waits can the final query drop its channel and answer. Host lookup and service names use the system resolver on the runtime worker pool.

## Network

The address, socket, TLS and idle connection files are pinned from globals-rust. socket2 (MIT or Apache-2.0) provides nonblocking TCP, Unix streams, UDP and multicast. Runtime waits own readiness registration. Tsonic owns retries, flow control, events and shutdown. Per-thread defaults and pools live on the program thread.

OpenSSL 3 (Apache-2.0) provides TLS. The openssl, openssl-sys and foreign-types crates (MIT or Apache-2.0) expose its operations and borrowed handles. Peer metadata belongs to the negotiated session. No application callback runs inside the OpenSSL ClientHello callback.

## HTTP

HTTP and HTTPS use the same Tsonic message parser and stream machinery. A Rust agent stores active handles, a generation and a shared idle pool. Destroying the agent closes both sets and advances the generation. HTTPS includes SHA-256 digests of credential material in the pool key using OpenSSL. httpdate (MIT or Apache-2.0) formats UTC response dates once per second per program thread. The structure check compares every shared Rust network source against its recorded globals-rust revision.

The first use of a global HTTP agent on a program loop registers one end action for both agents. It closes tracked and pooled sockets before thread-local destruction. A lookup before a loop exists defers registration to use inside the loop.

## HTTP/2

nghttp2 1.72.0 (MIT) owns frame validation, HPACK and flow control. With
1.68 an invalid request can close the whole connection. The bundled
version confines the reset to the offending stream.

Before packing, verify the upstream archive against the same SHA-256
as node-csharp. Include its unchanged lib directory and COPYING in the
npm package. Cargo builds the C sources with cc only for the http2
feature and links them statically with hidden symbols. This needs the
host C toolchain. Cargo never downloads the archive or probes a system
nghttp2 installation.

The session retains its callback state until nghttp2 releases the session. Input callbacks copy fields and data into ordered events. The connection receives credit immediately and the stream receives credit on consumption. A pending write owns its bytes through the last read callback or stream close.

## Cargo features

The Tsonic manifest supplies the import namespace and internal modules. Rust target design part 6 reads enabled features from the consuming Cargo.toml through Cargo metadata. Missing features produce RUST_LINK at a reached declaration. The default feature set is empty. A program using only node:path needs none of the networking libraries.

| Import | Cargo feature | Native dependencies |
| --- | --- | --- |
| node:url and operations parsing URL strings | url | idna |
| node:util TextDecoder | util | encoding_rs |
| node:readline and node:readline/promises | readline | encoding_rs, unicode-width |
| node:dns, node:dns/promises | dns | socket2, c-ares |
| node:dgram | dgram | socket2 |
| node:net, node:tls | net, tls respectively | socket2 and OpenSSL for the shared connection implementation |
| node:http, node:https | http, https respectively | TLS, httpdate and the HTTPS credential digest |
| node:http2 | http2 | HTTP transport and nghttp2 |
| node:crypto | crypto | OpenSSL and zeroize |
| node:zlib | zlib | libz-sys, brotli and zstd-safe |
| node:worker_threads | worker_threads | rustix |

## Crypto

The Tsonic surface and limits follow node-mojo. Rust uses OpenSSL contexts for streaming hashes, HMAC and ciphers. A handle shares its finalization state across aliases. OpenSSL owns private keys. zeroize (MIT or Apache-2.0) clears owned key and password buffers on release. Secret comparison calls OpenSSL's constant-time comparison. The runtime worker pool receives owned inputs for asynchronous derivation and key generation.

Authenticated decryption requires a tag before finalization for every cipher carrying the OpenSSL AEAD flag. A failed finalization consumes the handle. Signing and verification retain a running digest and apply the key only at finalization.

### Compression

The zlib feature uses libz-sys (MIT or Apache-2.0), brotli (BSD-3-Clause)
and zstd-safe (MIT or Apache-2.0). Each transform owns one streaming codec
and returns a bounded block on each worker turn. Whole-buffer calls enforce
maxOutputLength before appending each block. CRC32 uses the same zlib.

### Terminal, utilities and performance

The portable modules use the existing OS snapshot and stream descriptors.
Readline keeps UTF-8 decoding state across chunks, a cursor and bounded
history. unicode-width (MIT or Apache-2.0) supplies column widths.
encoding_rs (MIT or Apache-2.0) provides streaming WHATWG legacy decoders.
Performance hooks share the globals clock and use the loop timer for
delay samples. Loop idle time belongs to the runtime.

### Child processes

std::process::Command receives the program environment snapshot. Child
exit uses a pidfd on Linux or an EVFILT_PROC queue on macOS. The parent
owns each nonblocking pipe until it transfers the pipe to a stream.
Synchronous collection polls all pipes and process exit together. Stream
notifications for standard descriptors exclude pipes.

The globals errno table also supplies os.constants.errno, child launch
codes and filesystem and process errors. Sockets classify retryable
errors first. Relative listeners keep the directory open across chdir.

### Workers

A worker is a child executable, using the same argument, environment
and pipe handling as child_process. It inherits one end of a Unix socket
pair. The other end sends the initial frame. rustix (MIT or Apache-2.0)
provides sendmsg, recvmsg and poll under the worker_threads feature.
Frames carry a tag, a little-endian uint32 payload length and the payload.
On transfer the first byte carries up to 253 descriptors, the socket first.
Before the payload come the undelivered input bytes, the unsent output
bytes and a table of offsets. Each section starts with its uint32 count.
For each additional descriptor one uint32 marks input (0xffffffff) or
its byte offset in output. Output offsets are nondecreasing and in bounds.
The reader never reads into the next frame. Dispatch keeps its current
payload for all listeners and excludes it from a handoff.
On macOS the sender includes a final pipe writer after the ports. A
one-shot read watch retains the sent descriptors until the receiver
closes that writer on receipt. This keeps the kernel from collecting
a socket while all references to it are in transit. The watch never
reads or writes a port and cannot keep the program running.
The outgoing frame owns duplicates until its first successful send.
Only acceptance retires the old endpoint, interrupting both waits. The
new owner resumes pending output immediately, before its own messages.
Broadcast rooms live on the program thread.
A timeout on captured output spans both process exit and pipe collection.
Once it fires or an output overflows, the parent interrupts pending reads,
closes its captured pipes and waits only for the direct child. Pipes
already passed to the caller remain under the caller’s control.

Key pair generation completes both PEM conversions before returning a pair. Streaming verification distinguishes the OpenSSL mismatch result from a failed verification operation. Sign and Verify reject odd-length hex updates before modifying the digest. PBKDF2 rejects extendable-output digests in the operation itself, including on the worker for asynchronous calls.

Each HTTP/2 event transfers its data or header vector to the single delivery branch for its kind.

## Source boundaries and packaging

Each public module owns its entry file in `src`. The structure check excludes those entry names from the root folder limit. A module's directory, Rust file and rules file count as one unit. Subject folders retain the 20-unit limit. Native functions have at most 60 lines and source files at most 600. Fixed foreign signatures retain their argument counts. These are FSEventStreamCreate and receive in the Mac watcher, nghttp2_submit_headers and nghttp2_submit_goaway in the HTTP/2 engine and header, data and read in its frame callbacks. Changing their widths would change the C ABI.

The shared constructors for child processes, DNS records, file metadata, OS and process values, TLS options and URL parts keep the portable parameter lists. Any internal parameter grouping belongs in the shared source.

Packaging extracts only lib and COPYING from the checksum-verified nghttp2 archive into a fresh directory. It replaces the prepared tree only after both the header and license are present. Cargo dependencies do not enter that source tree.

## Rust native boundaries

A typed owner releases each acquired resource in Drop. Borrow inputs for
the call and publish only the initialized output covered by its status
and returned length. A callback borrows its registered context until it
returns and contains panics at the ABI boundary. Use safe Rust between
individual foreign calls and pointer accesses. Keep an unsafe caller
contract only when the caller must establish a storage or lifetime fact.

Use rustix for system calls with the same flags, errors and ownership.
A foreign function is safe to call when its declared types prove all its
preconditions. An opaque object that the library updates through a shared
reference has interior mutability. Callbacks borrow state only for the call.
