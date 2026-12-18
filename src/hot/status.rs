use crate::Global;

/// Where hot reload stands, as a GPUI global: observe it with `cx.observe_global::<HotStatus>`
/// to show it (a devtools badge, a toast on a failed patch).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HotStatus {
    /// The current state.
    pub state: HotState,
    /// How many patches landed since the app started.
    pub patches: u32,
}

impl Global for HotStatus {}

/// One step of the hot reload cycle.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum HotState {
    /// Hot reload is compiled out, or the app was not started by a devserver.
    #[default]
    Off,
    /// Looking for the devserver.
    Connecting,
    /// Connected and waiting for a change.
    Idle,
    /// The devserver is compiling a patch.
    Patching,
    /// The devserver is doing a full rebuild; the app will be restarted.
    Rebuilding,
    /// The last patch or rebuild failed; the app keeps running its previous code.
    Failed(String),
    /// The devserver went away; no more patches will arrive.
    Disconnected,
}

impl HotStatus {
    /// The status, or `Off` before [`crate::hot::init`].
    pub fn get(cx: &crate::App) -> Self {
        cx.try_global::<Self>().cloned().unwrap_or_default()
    }
}
