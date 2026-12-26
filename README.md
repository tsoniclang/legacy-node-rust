# @tsonic/node-rust

This package supplies the `node:` modules for Tsonic programs compiled to Rust. The compiler command uses synchronous file, path and process operations. Use Rust 1.98.1 or later and edition 2024 on Linux x64 or macOS on Apple silicon.

Start in a [Rust application](https://github.com/tsoniclang/tsonic/blob/main/docs/handbook/rust/build.md) with the runtime crate
from `@tsonic/rust`. Keep the `node:path` import when switching targets. Install the
[matching package for JavaScript, Mojo, C# or Rust](https://github.com/tsoniclang/tsonic/blob/main/docs/handbook/modules/packages.md#match-the-import-to-the-package)
for Tsonic 0.3.0.

```sh
npm install @tsonic/node-rust
cargo add --path node_modules/@tsonic/node-rust
cargo fetch
```

Some imports require [Cargo features](https://github.com/tsoniclang/tsonic/blob/main/docs/handbook/rust/libraries.md#enable-the-features-you-use).
For `node:dns`, add `--features dns` to the `cargo add` command.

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

For example, an HTTP server using only `createServer` needs `http`. An HTTP client that parses a URL string needs `http,url`. Buffer and StringDecoder need no optional codecs.

For a source checkout, place the Rust backend at `../rust` so Cargo resolves
`../rust/runtime`. See [host differences](docs/differences.md).

## Modules

Use the `node:` prefix with these names.

| Area | Modules |
| --- | --- |
| Files and processes | fs, fs/promises, path, path/posix, path/win32, os, process, child_process, worker_threads |
| Data | buffer, string_decoder, url, querystring, crypto, zlib |
| I/O and events | console, events, readline, readline/promises, stream, stream/consumers, stream/promises, timers, timers/promises, tty |
| Networking | dns, dns/promises, dgram, net, tls, http, https, http2 |
| Utilities | assert, assert/strict, perf_hooks, util |

The npm package includes the [nghttp2](https://github.com/nghttp2/nghttp2)
1.72.0 library sources under the MIT license (see `native/nghttp2/COPYING`).
Cargo builds them with the host C compiler when using `node:http2`.
For a source checkout run `npm run prepare:http2` before building that feature.

## Host requirements

Install Rust 1.98.1 and a C toolchain. On Ubuntu 24.04 use `build-essential`.
On Apple silicon use the Xcode Command Line Tools.

On macOS, `accept` can close the queued connection on descriptor exhaustion,
but the listener reports `EMFILE`, backs off and accepts new connections
when descriptors become available.

Cargo enables no optional features by default. DNS uses `socket2` and the
`c-ares` crate, which builds its bundled C library with CMake. Datagram
sockets use `socket2` alone. The net, TLS and HTTP features share the
OpenSSL transport. HTTPS also enables crypto. HTTP/2 adds the packaged
nghttp2 sources. Crypto independently uses OpenSSL. The zlib feature adds
Brotli, Zstandard and `libz-sys`, which selects a system or bundled zlib.

Only nghttp2 is distributed here as C source. For application notices,
include the licenses of the libraries actually linked through Cargo or
the host, including any bundled copies.

| Library | Ubuntu 24.04 | macOS on Apple silicon |
| --- | --- | --- |
| OpenSSL 3 for TLS and cryptography | Install `libssl-dev` and `pkg-config` | Install `openssl@3` with Homebrew |
| DNS | Install `cmake` to compile bundled c-ares | Install `cmake` with Homebrew to compile bundled c-ares |
| HTTP/2, zlib, Brotli and Zstandard | No additional package | No additional package |

To build OpenSSL from source instead, enable the `vendored` feature of the `openssl` crate in the application’s Cargo manifest.
