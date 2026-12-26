# node-rust

The [common contract](https://github.com/tsoniclang/node-js/blob/main/docs/scope.md) defines the public modules. The Rust package takes its Tsonic sources and native facts from node-mojo. The form manifest identifies the source revision and the files reused unchanged. The package is under development.

## Responsibilities

Tsonic owns argument validation, overloads, subscriptions and portable algorithms. Rust 1.98.1 edition 2024 provides the native operations on Linux x64 and macOS on Apple silicon. Part 6 of the Rust target design defines the installed crate boundary. Each declaration has an adjacent rules file. The crate root selects native modules by path. Recoverable failures cross the boundary as Result. A handle clone must refer to the same state. Callbacks stay on the program thread.

## Host operations

Paths use the shared lexical rules, including Windows paths on Unix. Only the working directory and environment require host access. File operations use std::fs and Unix metadata. Errors identify the path. Directory removal inspects links without following them. The executable precedes the original argument vector. Standard output and error are written as UTF-8 and flushed.

Use libc (MIT or Apache-2.0) for Unix operations absent from std. Each unsafe call documents the lifetime and validity of its inputs.

## Timers

The loop owns registrations. Handles share cancellation and reference state. A referenced timer alone does not keep the program alive. Intervals count undelivered ticks. The timer handle implementation is pinned to globals-rust.
