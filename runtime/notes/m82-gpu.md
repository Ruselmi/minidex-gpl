# M8.2 software GPU pipeline (`m82_gpu`)

Clean-room, dependency-free software rendering foundation in
`src/m82_gpu.rs`, with integration tests in `tests/m82_gpu.rs`.
It renders into an in-memory color + depth target and exports through the
existing `surface::Surface` helpers (RGB888 / BMP), so it plugs into the
same snapshot path as the stub View renderer.

## API overview

### Math and transforms

- `Matrix4` — column-major `[f32; 16]` (matches GLES uniform upload order):
  `identity`, `mul`, `translate`, `scale`, `rotate_x/y/z`, `ortho`,
  `perspective`, `look_at`, `transform_vec4`, `transform_point`
  (with perspective divide).
- `TransformStack` — GL-style push/pop matrix stack:
  `new`, `push`, `pop`, `current`, `load_identity`, `load_matrix`,
  `multiply`, `translate`, `rotate` (`rotate_z`), `rotate_x/y/z`, `scale`,
  `ortho`, `perspective`, `look_at`. Operations post-multiply the top of
  stack, so the most recent transform applies first.

### Color and framebuffer

- `Color { r, g, b, a: f32 }` with named constants, `from_u8`,
  `from_u32_rgba` / `to_u32_rgba` (`0xRRGGBBAA`, Android packing),
  `from/to_rgb888`, `from/to_rgb565`, `lerp`, `mul`, `clamp`.
- `ColorFormat::{Rgba8888, Rgb565}` — 4 bytes/pixel (RGBA order) or
  2 bytes/pixel (little-endian RGB565).
- `Framebuffer { width, height, format, pixels, depth }`:
  `new`, `clear`, `clear_color`, `clear_depth`, `set_pixel`, `pixel`,
  `depth_at`, `set_depth`, `to_rgb888`, `to_rgba8888`, `to_rgb565`,
  `to_surface`, `to_bmp` (24-bit bottom-up BMP via `Surface::to_bmp`).
  Depth is `f32` in `[0, 1]`, cleared to `1.0`.

### Textures

- `Texture` stores tightly packed RGBA8888, row 0 top (so UV `(0, 0)` is the
  top-left texel — note GLES's `glTexImage2D` treats the first row as
  bottom unless the image is flipped by the app; the VM uploader should
  flip rows on upload or flip `v` to match app expectations).
  Constructors: `from_rgba`, `from_rgb888`, `from_rgb565`, `solid`,
  `checker`; accessor `texel(x, y)`.
- Sampling: `sample` (uses `mag_filter`), `sample_nearest`, `sample_linear`
  (bilinear, texel-center based). No mip/LOD derivatives are tracked, so
  `min_filter` is stored for state parity only.
- Wrapping: `TextureWrap::{ClampToEdge, Repeat, MirroredRepeat}` per axis.
- Parameter mapping: `set_param(pname, value) -> bool` and
  `get_param(pname) -> Option<i32>` accept the GLES constants
  `GL_TEXTURE_MAG_FILTER`, `GL_TEXTURE_MIN_FILTER`, `GL_TEXTURE_WRAP_S`,
  `GL_TEXTURE_WRAP_T` with `GL_NEAREST`, `GL_LINEAR`, `GL_CLAMP_TO_EDGE`,
  `GL_REPEAT`, `GL_MIRRORED_REPEAT`. Unknown names/values return `false`
  (maps to `GL_INVALID_ENUM`). Defaults follow GLES: `GL_NEAREST` filters,
  `GL_REPEAT` wrap.

### Rasterizer and pipeline

- `Vertex { pos: [f32; 3], color: Color, uv: [f32; 2] }` with `new`, `xy`,
  `xyz`, `with_color`, `with_uv`, `with_pos`; `VertexBuffer` is a thin
  `Vec<Vertex>` wrapper for `draw_buffer(mode, &vb, first, count)`.
- `Primitive::{Points, Lines, LineStrip, Triangles, TriangleStrip,
  TriangleFan}` with `from_gl` / `to_gl` mapping the GLES mode constants.
- `Pipeline` owns `framebuffer`, `state`, `transform`, `shader`, `texture`:
  - `new(width, height, format)`, `with_framebuffer`, `clear`,
    `set_shader`, `bind_texture`, `set_viewport`, `set_scissor`,
    `set_alpha_blending`, `reset_state`.
  - `draw_arrays(mode, &[Vertex])`, `draw_range(mode, &[Vertex], first,
    count)`, `draw_elements(mode, &[Vertex], &[u32])`,
    `draw_elements_u16`, `draw_buffer`.
- `RenderState`: `cull` (`CullMode::{None, Back, Front}`), `depth_test`,
  `depth_write`, `depth_func` (`DepthFunc::{Never, Less, LessEqual, Equal,
  Greater, GreaterEqual, Always}`), `blend: Option<BlendState>`, `viewport`,
  `scissor`. Defaults match GLES: culling/depth-test/blend disabled, depth
  write on, `Less`.
- `BlendState` factors (`BlendFactor::{Zero, One, SrcColor,
  OneMinusSrcColor, SrcAlpha, OneMinusSrcAlpha, DstColor, OneMinusDstColor,
  DstAlpha, OneMinusDstAlpha}`) plus presets `ALPHA`, `ADDITIVE`,
  `PREMULTIPLIED`; exported helper `blend_colors(state, src, dst)`.
- `Shader::{Flat(Color), VertexColor, Gradient { from, to, horizontal },
  Textured { tint }}` — vertex color is interpolated perspective-correctly
  (via `1/w`); gradient is evaluated in screen space over the viewport;
  textured multiplies `texture * vertexColor * tint`.
- Screen convention: top-left origin, +y down. Vertex positions pass through
  `transform.current()`, are rejected when clip `w <= 0`, then map NDC to the
  viewport (`(ndc.x*0.5+0.5)`, `(0.5 - ndc.y*0.5)`). Front faces are CCW in
  NDC (GLES default), which is a negative signed area in y-down screen
  space. Triangles use the top-left fill rule so shared edges are covered
  exactly once; lines are clipped analytically to viewport ∩ scissor with
  Liang–Barsky; all fragments are clipped to viewport ∩ scissor ∩
  framebuffer.
- `render_demo(width, height, format)` draws a gradient background,
  checker-textured quad, alpha-blended triangle, line and points; used by
  the BMP test (`target/tmp/m82_gpu_demo.bmp`) and handy for smoke checks.

## Mapping to GLES20 / EGL calls

| GLES20 call | `m82_gpu` equivalent |
| --- | --- |
| `glClearColor` + `glClear(COLOR_BUFFER_BIT)` | `Pipeline::clear(color)` / `Framebuffer::clear_color` |
| `glClear(DEPTH_BUFFER_BIT)` | `Framebuffer::clear_depth(1.0)` |
| `glViewport(x, y, w, h)` | `state.viewport = Some(Rect::new(x, y, w, h))` |
| `glScissor` + `glEnable(GL_SCISSOR_TEST)` | `state.scissor = Some(Rect)` |
| `glEnable(GL_CULL_FACE)`, `glCullFace`, `glFrontFace` | `state.cull = CullMode::{Back, Front}` (fixed CCW front) |
| `glEnable(GL_DEPTH_TEST)`, `glDepthFunc`, `glDepthMask` | `state.depth_test`, `state.depth_func`, `state.depth_write` |
| `glEnable(GL_BLEND)`, `glBlendFunc(s, d)` | `state.blend = Some(BlendState { src, dst })` |
| `glDrawArrays(mode, first, count)` | `Pipeline::draw_range(mode, verts, first, count)` (or `draw_arrays`) |
| `glDrawElements(mode, count, type, idx)` | `Pipeline::draw_elements` (u32) / `draw_elements_u16` |
| `glVertexAttribPointer` for position/color/texcoord | `Vertex { pos, color, uv }` layout |
| `glGenTextures`, `glBindTexture`, `glActiveTexture` | `Pipeline::bind_texture(Some(Texture))` |
| `glTexImage2D` | `Texture::from_rgba` / `from_rgb888` / `from_rgb565` |
| `glTexParameteri` (MIN/MAG/WRAP_S/WRAP_T) | `Texture::set_param(GL_TEXTURE_*, value)` |
| `glTexSubImage2D` | rebuild the `Texture` (small, infrequent uploads) |
| `glUniformMatrix4fv` (MVP) | `Matrix4::mul` chain into `TransformStack::load_matrix`, or `transform.*` helpers |
| GLES1-style `glTranslatef`/`glRotatef`/`glScalef`/`glOrthof`/matrix mode stack | `TransformStack::{push, pop, translate, rotate*, scale, ortho, perspective}` |
| Vertex/fragment shader (flat color) | `Shader::Flat(color)` |
| Shader with per-vertex color varying | `Shader::VertexColor` |
| Gradient shader | `Shader::Gradient { from, to, horizontal }` |
| Texture shader with sampler2D + tint | `Shader::Textured { tint }` + bound `Texture` |
| `glReadPixels` / EGL surface present | `Framebuffer::to_rgb888` / `to_rgba8888` / `to_rgb565` / `to_surface().to_bmp()` |
| `glGetError` on invalid enum | `Texture::set_param` returns `false`, `Primitive::from_gl` returns `None` |

## VM integration plan (not edited here)

1. **Context**: add a per-VM GPU context (e.g. in the future GLES native
   module) holding `Pipeline`, bound `Texture`s keyed by GL handle,
   pending vertex arrays, current shader, and viewport/scissor state.
   All GLES20 Java static methods (`android.opengl.GLES20`) dispatch to it.
2. **GLSurfaceView / EGL**: `eglCreateWindowSurface`/`eglMakeCurrent` furnish
   a `Framebuffer` sized from the `SurfaceView`; `GLSurfaceView.Renderer`
   callbacks (`onSurfaceCreated`, `onSurfaceChanged`, `onDrawFrame`) run on
   the UI thread; `eglSwapBuffers` converts the framebuffer with
   `to_rgb888()` and hands it to the existing `surface.rs` compositor /
   snapshot path, so `screencap` and BMP/PNG exports match the M6 presenter
   flow.
3. **Shaders**: `glCreateShader`/`glShaderSource`/`glCompileShader` can be
   accepted as opaque handles; the program recorder classifies the linked
   program's behavior (uniform `vec4` color → `Shader::Flat`; varying color
   → `Shader::VertexColor`; `sampler2D` → `Shader::Textured`; UV gradient →
   `Shader::Gradient`) or falls back to `Flat` while emitting a logcat
   warning. `glGetUniformLocation`/`glUniform*` write into that shader.
4. **Buffers**: `glBufferData`/`glBufferSubData` for `FloatBuffer` vertex
   arrays map to `VertexBuffer`; `glVertexAttribPointer` records
   stride/offset for pos/color/uv; `glEnableVertexAttribArray` tracks which
   attributes default to white / zero UV.
5. **Matrix uniforms**: `glUniformMatrix4fv` writes `Matrix4::from_array`;
   the draw call sets `TransformStack::load_matrix(mvp)`.
6. **M6 CI probe compatibility**: the existing `glprobe` app clears to
   `(0.05, 0.75, 0.90, 1)` and draws an orange triangle from a
   `FloatBuffer`, which maps to `Pipeline::clear` + `Shader::Flat` +
   `draw_arrays(Primitive::Triangles, ...)`; this module covers that path.

## Tests

`tests/m82_gpu.rs` (run with `cargo test --test m82_gpu --lib -j 1`):

- matrix multiply/rotation/ortho/perspective/look-at, transform stack;
- RGBA8888/RGB565 framebuffer roundtrip, RGB565 rendering, Surface/BMP
  export;
- triangle coverage with top-left rule (exact pixel counts), winding
  independence, back/front culling, viewport and scissor clipping,
  off-screen triangle clipping, strip/fan;
- depth testing (`Less`/`Greater`, write mask), alpha/additive blending and
  factor math;
- texture nearest/bilinear sampling, all wrap modes, GLES parameter
  mapping and texture constructors, textured quad, tint modulation;
- vertex-color gradient, screen-space gradient;
- points, lines with analytic clipping, line strips, array vs indexed vs
  u16 draws, vertex buffer ranges;
- demo scene rendering and BMP write to `target/tmp/m82_gpu_demo.bmp`.

Module-local unit tests in `src/m82_gpu.rs` cover color packing, RGB565
quantization, mirrored-repeat wrap math, rect intersection, and transform
stack base protection.

## Known limits / follow-ups

- No near/far plane geometric clipping: primitives with any clip `w <= 0`
  are dropped (fine for 2D/UI and simple perspective demos; a full clipper
  can be layered into `draw_triangle` later).
- No mipmaps, anisotropic filtering, stencil buffer, MSAA, or vertex
  texture units beyond unit 0.
- Line rasterization is 1px DDA (no `glLineWidth`), point size is 1px.
- Blending operates on 8-bit normalized values (matches GLES fixed point).
