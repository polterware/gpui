//! Hot reload: patched Rust code lands in the running app.
//!
//! With the `hot-reload` feature, an app started by `dx serve --hot-patch` receives each patched
//! build of its Rust code while it runs: the patch is applied on the main thread, between frames,
//! and every window draws again. State in entities survives, because only code changes.
//!
//! Nothing is asked of the app: [`Application::run`](crate::Application::run) calls [`init`], and
//! every view's `render` already goes through the jump table, because `AnyView`'s render funnel
//! wraps it in [`call`]. An app only reaches for [`call`] itself for an entry point outside
//! rendering that should run patched code too (a long-lived task's step, a callback it stored).
//!
//! Without the feature, [`call`] is a plain call, [`init`] only records [`HotState::Off`], and
//! nothing else is compiled in, so a release build pays nothing.
//!
//! What can change live: function bodies, including new functions and new calls. What needs a
//! restart: a struct's or enum's fields, and code that already ran once, such as `main` or a
//! view's constructor. Code reached through a function pointer taken before the patch keeps
//! running the old version, so build such lists inside [`call`].

mod status;

#[cfg(feature = "hot-reload")]
mod client;
#[cfg(feature = "hot-reload")]
mod driver;
#[cfg(feature = "hot-reload")]
pub mod protocol;

pub use status::{HotState, HotStatus};

use crate::App;

/// Runs `f` through the hot reload jump table, so the newest patched version of the code it
/// reaches is what runs. Rendering is already wrapped; use this for any other entry point that
/// runs again after a patch.
#[cfg(feature = "hot-reload")]
pub fn call<O>(f: impl FnMut() -> O) -> O {
    subsecond::call(f)
}

/// Runs `f`. Hot reload is compiled out.
#[cfg(not(feature = "hot-reload"))]
#[inline(always)]
pub fn call<O>(mut f: impl FnMut() -> O) -> O {
    f()
}

/// Connects to the devserver that launched the app, when there is one, and applies its patches.
/// [`Application::run`](crate::Application::run) calls this; its progress is the [`HotStatus`]
/// global.
pub fn init(cx: &mut App) {
    cx.set_global(HotStatus::default());
    #[cfg(feature = "hot-reload")]
    driver::start(cx);
}

/// Whether hot reload was compiled in.
pub const fn is_enabled() -> bool {
    cfg!(feature = "hot-reload")
}

/// Writes one line about the cycle to stderr, ignoring a write that fails.
///
/// The app inherits the devserver's stderr, so that pipe breaks when the devserver goes away —
/// exactly when the disconnect is logged. `eprintln!` panics when the write fails, which aborted
/// the app it is supposed to keep running; this never does.
#[cfg(feature = "hot-reload")]
pub(crate) fn log(message: std::fmt::Arguments<'_>) {
    use std::io::Write as _;
    let _ = writeln!(std::io::stderr(), "[gpui::hot] {message}");
}

// The fat link `dx` makes for hot-patching drops the frameworks that gpui's dependencies ask
// for through build scripts; name the one it loses again.
#[cfg(all(feature = "hot-reload", target_os = "macos"))]
#[link(name = "IOSurface", kind = "framework")]
unsafe extern "C" {}
