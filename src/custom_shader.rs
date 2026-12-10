use std::sync::{Mutex, OnceLock};

/// Describes a Metal shader program. Vertex buffer 0 contains six float2 unit-quad
/// vertices, buffer 1 contains an array of float4 bounds in device pixels, buffer 2
/// contains the float2 viewport size, buffer 3 contains an array of float4 content
/// masks, and buffer 4 contains tightly packed instance bytes. Bounds and masks are
/// (x, y, width, height). Buffers 1, 3, and 4 are also bound to the fragment stage.
/// Textures are bound to consecutive fragment texture slots starting at 0. The renderer
/// clips each batch to the content-mask rectangle, so the shader is only responsible for
/// finer clipping (such as rounded or soft masks) and for outputting straight alpha.
#[derive(Clone, Debug)]
pub struct ShaderDesc {
    /// Diagnostic name.
    pub name: String,
    /// Metal shading language source.
    pub source: String,
    /// Vertex entry point.
    pub vertex_function: String,
    /// Fragment entry point.
    pub fragment_function: String,
    /// Size of each instance in bytes.
    pub instance_size: usize,
}

/// A registered shader program.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct ShaderId(pub(crate) usize);
/// A texture owned by one window's renderer.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct CustomTextureId(pub(crate) u64);

static SHADERS: OnceLock<Mutex<Vec<ShaderDesc>>> = OnceLock::new();
impl crate::App {
    /// Registers a shader for lazy compilation by each renderer.
    pub fn register_shader(&mut self, desc: ShaderDesc) -> ShaderId {
        let mut shaders = SHADERS.get_or_init(Default::default).lock().unwrap();
        let id = ShaderId(shaders.len());
        shaders.push(desc);
        id
    }
}
#[cfg(all(target_os = "macos", not(feature = "macos-blade")))]
pub(crate) fn shader_desc(id: ShaderId) -> Option<ShaderDesc> {
    SHADERS.get()?.lock().ok()?.get(id.0).cloned()
}
