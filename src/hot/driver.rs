//! The main-thread side: applies patches between frames, keeps [`HotStatus`], and redraws.

use futures::StreamExt as _;
use futures::channel::mpsc::{UnboundedReceiver, unbounded};

use super::client::{self, Signal};
use super::log;
use super::protocol::{self, Event, JumpTable};
use super::status::{HotState, HotStatus};
use crate::{App, BorrowAppContext as _};

/// Loads a patch into the process.
pub(crate) type Apply = fn(JumpTable) -> Result<(), String>;

/// Connects when the app was launched by a devserver; otherwise hot reload stays `Off`.
pub(crate) fn start(cx: &mut App) {
    let lookup = |key: &str| std::env::var(key).ok();
    let Some(endpoint) = protocol::endpoint(lookup) else {
        return;
    };
    // The first call fixes the reference, and must come from the main executable.
    let aslr_reference = subsecond::aslr_reference() as u64;
    let pid = std::process::id();
    let uri = protocol::handshake_uri(&endpoint, aslr_reference, protocol::build_id(lookup), pid);
    let (tx, rx) = unbounded();
    client::spawn(uri, pid, tx);
    run(cx, rx, apply_patch);
}

fn apply_patch(table: JumpTable) -> Result<(), String> {
    // SAFETY: the table comes from the devserver that launched this process and is for its pid
    // (`protocol::parse` checks), and it is applied on the main thread between frames, so no
    // hot function is mid-call while the jump table changes.
    unsafe { subsecond::apply_patch(table) }.map_err(|err| err.to_string())
}

/// Handles the client's signals on the main thread until the channel closes.
pub(crate) fn run(cx: &mut App, mut rx: UnboundedReceiver<Signal>, apply: Apply) {
    set_state(cx, HotState::Connecting);
    cx.spawn(async move |cx| {
        while let Some(signal) = rx.next().await {
            if cx.update(|cx| handle(cx, signal, apply)).is_err() {
                break;
            }
        }
    })
    .detach();
}

fn handle(cx: &mut App, signal: Signal, apply: Apply) {
    match signal {
        Signal::Connected => {
            log(format_args!("connected to the devserver"));
            set_state(cx, HotState::Idle)
        }
        Signal::Disconnected(reason) => {
            if let Some(reason) = reason {
                log(format_args!("devserver: {reason}"));
            }
            set_state(cx, HotState::Disconnected);
        }
        Signal::Event(Event::PatchStarted) => set_state(cx, HotState::Patching),
        Signal::Event(Event::Patch(table)) => match apply(*table) {
            Ok(()) => {
                let count = cx.update_global::<HotStatus, _>(|status, _| {
                    status.state = HotState::Idle;
                    status.patches += 1;
                    status.patches
                });
                log(format_args!("patch {count} applied, redrawing"));
                cx.refresh_windows();
            }
            Err(err) => {
                log(format_args!("patch failed: {err}"));
                set_state(cx, HotState::Failed(err));
            }
        },
        Signal::Event(Event::RebuildStarted | Event::ReloadRequested) => {
            set_state(cx, HotState::Rebuilding)
        }
        Signal::Event(Event::RebuildFailed) => {
            set_state(cx, HotState::Failed("full rebuild failed".into()))
        }
        Signal::Event(Event::Shutdown) => set_state(cx, HotState::Disconnected),
    }
}

fn set_state(cx: &mut App, state: HotState) {
    if !cx.has_global::<HotStatus>() {
        cx.set_global(HotStatus::default());
    }
    cx.update_global::<HotStatus, _>(|status, _| status.state = state);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Context, IntoElement, Render, TestAppContext, Window, div};
    use futures::channel::mpsc::UnboundedSender;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU32, Ordering};

    fn table() -> Box<JumpTable> {
        Box::new(JumpTable {
            lib: PathBuf::from("/tmp/libapp-patch.dylib"),
            map: Default::default(),
            aslr_reference: 0,
            new_base_address: 0,
            ifunc_count: 0,
        })
    }

    fn ok(_: JumpTable) -> Result<(), String> {
        Ok(())
    }

    fn fails(_: JumpTable) -> Result<(), String> {
        Err("dlopen: no such file".into())
    }

    fn started(cx: &mut TestAppContext, apply: Apply) -> UnboundedSender<Signal> {
        let (tx, rx) = unbounded();
        cx.update(|cx| {
            crate::hot::init(cx);
            run(cx, rx, apply);
        });
        tx
    }

    fn state(cx: &mut TestAppContext) -> HotStatus {
        cx.run_until_parked();
        cx.update(|cx| HotStatus::get(cx))
    }

    #[crate::test]
    fn without_a_devserver_it_stays_off(cx: &mut TestAppContext) {
        cx.update(crate::hot::init);
        assert_eq!(state(cx).state, HotState::Off);
    }

    #[crate::test]
    fn walks_the_cycle(cx: &mut TestAppContext) {
        let tx = started(cx, ok);
        assert_eq!(state(cx).state, HotState::Connecting);
        tx.unbounded_send(Signal::Connected).unwrap();
        assert_eq!(state(cx).state, HotState::Idle);
        tx.unbounded_send(Signal::Event(Event::PatchStarted))
            .unwrap();
        assert_eq!(state(cx).state, HotState::Patching);
        tx.unbounded_send(Signal::Event(Event::Patch(table())))
            .unwrap();
        assert_eq!(
            state(cx),
            HotStatus {
                state: HotState::Idle,
                patches: 1
            }
        );
        tx.unbounded_send(Signal::Event(Event::Patch(table())))
            .unwrap();
        assert_eq!(state(cx).patches, 2);
        tx.unbounded_send(Signal::Event(Event::RebuildStarted))
            .unwrap();
        assert_eq!(state(cx).state, HotState::Rebuilding);
        tx.unbounded_send(Signal::Event(Event::RebuildFailed))
            .unwrap();
        assert!(matches!(state(cx).state, HotState::Failed(_)));
        tx.unbounded_send(Signal::Disconnected(None)).unwrap();
        assert_eq!(state(cx).state, HotState::Disconnected);
    }

    #[crate::test]
    fn a_failed_patch_keeps_the_count_and_says_why(cx: &mut TestAppContext) {
        let tx = started(cx, fails);
        tx.unbounded_send(Signal::Connected).unwrap();
        tx.unbounded_send(Signal::Event(Event::Patch(table())))
            .unwrap();
        assert_eq!(
            state(cx),
            HotStatus {
                state: HotState::Failed("dlopen: no such file".into()),
                patches: 0
            }
        );
    }

    static RENDERS: AtomicU32 = AtomicU32::new(0);

    struct Probe;

    impl Render for Probe {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            RENDERS.fetch_add(1, Ordering::SeqCst);
            div()
        }
    }

    #[crate::test]
    fn a_patch_redraws_every_window(cx: &mut TestAppContext) {
        let tx = started(cx, ok);
        let window = cx.add_window(|_, _| Probe);
        window.update(cx, |_, window, _| window.refresh()).unwrap();
        cx.run_until_parked();
        let before = RENDERS.load(Ordering::SeqCst);
        tx.unbounded_send(Signal::Event(Event::Patch(table())))
            .unwrap();
        cx.run_until_parked();
        assert!(RENDERS.load(Ordering::SeqCst) > before);
    }
}
