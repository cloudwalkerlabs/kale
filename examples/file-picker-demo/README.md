# Native file picker demo

The demo opens the system document picker on Android and a window-modal open
panel on AppKit. Choose a document to read up to 64 KiB on a worker thread. Close
the picker to see a cancellation result.

```sh
cargo run -p file-picker-demo
cargo kale run --target android -p file-picker-demo
```

A component calls `kale::use_file_picker(ctx)` once during setup, then calls
`pick` from a UI event. Launch errors are returned by `pick`. The completion
callback receives a `FilePickResult`, where `Ok(None)` is user cancellation.
The callback is discarded when the component is disposed.

`PickedFile::open` opens a sequential Rust reader. Android documents can be
provided by another app or a cloud provider. Use the reader for access, and
treat `PickedFile::name` as display text. A document handle is intended for
reading during the current session.
