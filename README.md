# GPUI

Polterware's fork of gpui 0.2.2, kept small and generic.

## Hot reload

With the `hot-reload` feature, patched Rust code lands in the running app: every view's render
goes through the jump table, the patch is applied on the main thread between frames, and every
window draws again with entity state kept. An app wires up nothing — `Application::run` connects
to the devserver when one launched the process, and `gpui::hot::HotStatus` is the global that
says where the cycle stands.

Patches are built by the Dioxus CLI, used only as a build tool (nothing of Dioxus is linked into
the app). Install the exact version `subsecond` is pinned to, apart from any other `dx` (Deno
ships one too):

```sh
cargo install dioxus-cli --version 0.7.10 --locked --root ~/.local/share/dioxus-cli
```

Then serve the app, or this crate's counter example:

```sh
~/.local/share/dioxus-cli/bin/dx serve --hot-patch --example hot_counter \
  --no-default-features --features runtime_shaders,font-kit,hot-reload --platform macos
```

`runtime_shaders` is how the apps consume this crate, and it keeps the build from needing
Xcode's Metal Toolchain to compile `shaders.metal`.

Edit a function body and the window draws the new code in a few seconds. Changing a struct's
fields, or code that only runs at startup (`main`, a view's constructor), needs a restart; so
does code reached through a function pointer taken before the patch, unless the list is rebuilt
inside `gpui::hot::call`.

Without the feature nothing of it is compiled: `call` is a plain call, `init` only records
`HotState::Off`, and neither `subsecond` nor `tungstenite` is built.
