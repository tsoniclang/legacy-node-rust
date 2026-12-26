# Rust host differences

After the first assignment or deletion through node:process, Tsonic libraries read a shared snapshot with those changes. A native library that calls getenv directly still sees the original process environment. Rust cannot safely change that environment while another thread might read it.

On macOS a program sending a worker port must wait for the recipient’s reply before exiting if delivery matters, because exit releases the references that protect ports in transit.
