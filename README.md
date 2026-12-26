# @tsonic/node-rust

This package supplies the node: modules for Tsonic programs compiled to Rust. The compiler command uses synchronous file, path and process operations. Build with Rust 1.98.1 on Linux x64 or macOS on Apple silicon.

This development package includes buffers, string decoding, paths, files, process, console, events, streams and timers. Install the Rust backend beside this package so Cargo resolves the same runtime as the compiled program. See [host differences](docs/differences.md).

The npm package includes the [nghttp2](https://github.com/nghttp2/nghttp2)
1.72.0 library sources under the MIT license (see `native/nghttp2/COPYING`).
Cargo builds them with the host C compiler when using `node:http2`.
For a source checkout run `npm run prepare:http2` before building that feature.
