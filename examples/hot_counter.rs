//! The smallest app whose code can change while it runs: a counter that keeps counting across a
//! patch. `cargo run --example hot_counter` opens it with hot reload off; under
//!
//! ```sh
//! dx serve --hot-patch --example hot_counter --features hot-reload --platform macos
//! ```
//!
//! edit `draw` and the window shows the change with the count kept. Nothing here wires hot
//! reload up: `Application::run` connects to the devserver and gpui's render funnel carries the
//! jump table.

use gpui::hot::{HotState, HotStatus};
use gpui::{
    App, AppContext as _, Application, Bounds, Context, IntoElement, MouseButton, Render,
    SharedString, Window, WindowBounds, WindowOptions, div, prelude::*, px, rgb, size,
};

struct Counter {
    count: u32,
}

impl Render for Counter {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.draw(window, cx)
    }
}

impl Counter {
    fn draw(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let status = HotStatus::get(cx);
        let hot = match &status.state {
            HotState::Off => "hot reload off".to_string(),
            state => format!("hot reload: {state:?}, {} patches", status.patches),
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .items_center()
            .justify_center()
            .bg(rgb(0x1b1b1b))
            .text_color(rgb(0xf2f2f2))
            .child(
                div()
                    .text_size(px(28.0))
                    .child(SharedString::from(format!("Count: {}", self.count))),
            )
            .child(
                div()
                    .id("increment")
                    .px(px(14.0))
                    .py(px(6.0))
                    .rounded(px(8.0))
                    .bg(rgb(0x2f6fed))
                    .cursor_pointer()
                    .child("Add one")
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.count += 1;
                            cx.notify();
                        }),
                    ),
            )
            .child(
                div()
                    .text_size(px(12.0))
                    .text_color(rgb(0x8a8a8a))
                    .child(SharedString::from(hot)),
            )
    }
}

fn main() {
    Application::new().run(|cx: &mut App| {
        cx.observe_global::<HotStatus>(|cx| cx.refresh_windows())
            .detach();
        let bounds = Bounds::centered(None, size(px(420.0), px(280.0)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            },
            |_, cx| cx.new(|_| Counter { count: 0 }),
        )
        .expect("window");
        cx.activate(true);
    });
}
