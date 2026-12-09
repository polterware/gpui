use gpui::{prelude::*, *};
use std::time::Instant;

const SOURCE: &str = r#"
#include <metal_stdlib>
using namespace metal;
struct Out { float4 position [[position]]; float2 uv; float4 mask [[flat]]; uint index [[flat]]; };
vertex Out custom_vertex(uint vid [[vertex_id]], uint iid [[instance_id]],
 constant float2 *vertices [[buffer(0)]], constant float4 *bounds [[buffer(1)]],
 constant float2 &viewport [[buffer(2)]], constant float4 *masks [[buffer(3)]]) {
 float2 xy = bounds[iid].xy + vertices[vid] * bounds[iid].zw;
 Out o; o.position = float4(xy.x / viewport.x * 2.0 - 1.0, 1.0 - xy.y / viewport.y * 2.0, 0, 1);
 o.uv = vertices[vid]; o.mask = masks[iid]; o.index = iid; return o;
}
fragment float4 custom_fragment(Out in [[stage_in]], constant float4 *colors [[buffer(4)]], texture2d<float> tex [[texture(0)]]) {
 if (any(in.position.xy < in.mask.xy) || any(in.position.xy >= in.mask.xy + in.mask.zw)) discard_fragment();
 constexpr sampler s(filter::linear); return tex.sample(s, in.uv) * colors[in.index];
}
"#;

struct Demo {
    shader: ShaderId,
    texture: CustomTextureId,
    start: Instant,
}
impl Render for Demo {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        window.request_animation_frame();
        let shader = self.shader;
        let texture = self.texture;
        let t = self.start.elapsed().as_secs_f32();
        div().size_full().child(
            canvas(
                |_, _, _| (),
                move |bounds, _, window, _| {
                    let gradient = linear_gradient(
                        90. + t.sin() * 45.,
                        linear_color_stop(rgb(0x263b75), 0.),
                        linear_color_stop(rgb(0x9d386b), 1.),
                    );
                    window.paint_quad(fill(bounds, gradient));
                    let quad = Bounds::new(
                        bounds.origin + point(px(40.), px(40.)),
                        size(px(180.), px(180.)),
                    );
                    let color = [1.0f32, 0.7, 0.7, 1.0];
                    let bytes: Vec<u8> = color.iter().flat_map(|v| v.to_ne_bytes()).collect();
                    window.paint_shader(quad, shader, &bytes, &[texture]);
                    window.paint_quad(fill(
                        Bounds::new(
                            bounds.origin + point(px(160.), px(160.)),
                            size(px(90.), px(90.)),
                        ),
                        rgb(0xffd65a),
                    ));
                },
            )
            .size_full(),
        )
    }
}
fn main() {
    Application::new().run(|cx: &mut App| {
        let shader = cx.register_shader(ShaderDesc {
            name: "example".into(),
            source: SOURCE.into(),
            vertex_function: "custom_vertex".into(),
            fragment_function: "custom_fragment".into(),
            instance_size: 16,
        });
        cx.open_window(WindowOptions::default(), |window, cx| {
            let texture = window.create_texture(
                2,
                2,
                &[
                    255, 255, 255, 255, 80, 120, 255, 255, 80, 120, 255, 255, 255, 255, 255, 255,
                ],
            );
            cx.new(|_| Demo {
                shader,
                texture,
                start: Instant::now(),
            })
        })
        .unwrap();
        cx.activate(true);
    });
}
