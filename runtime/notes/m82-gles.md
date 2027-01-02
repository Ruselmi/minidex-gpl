# M8.2 GLES20 dispatch layer (`gles_dispatch`)

Clean-room GLES20 call dispatcher over the M8.2 software GPU
(`src/m82_gpu.rs`). `src/gles_dispatch.rs` is standalone: `lib.rs` is not
edited. `tests/m82_gles.rs` includes it with `#[path]` and aliases
`crate::m82_gpu` to the library module, so registering the file later is a
one-line `pub mod gles_dispatch;`.

## Context model

`GlesContext` owns the whole GLES state machine plus one m82 `Pipeline`
(RGBA8888 by default; `with_format` accepts `ColorFormat::Rgb565`):

- **State**: `clear_color`, `viewport`, `scissor`, enable flags for
  `GL_DEPTH_TEST`, `GL_BLEND`, `GL_CULL_FACE`, `GL_SCISSOR_TEST`, depth
  func/mask, blend src/dst factors, cull face mode. `sync_state` mirrors
  them onto `Pipeline::state` before every draw. `glClear` honors the
  scissor rectangle when `GL_SCISSOR_TEST` is enabled.
- **Buffers**: `glGenBuffers`/`glBindBuffer`/`glBufferData` (raw bytes plus
  `gl_buffer_data_f32` / `_u16` / `_u32` helpers) for `GL_ARRAY_BUFFER` and
  `GL_ELEMENT_ARRAY_BUFFER`.
- **Vertex attribs**: 16 slots with `glVertexAttribPointer` (size 1–4,
  `GL_FLOAT`, `GL_UNSIGNED_BYTE` with optional normalization, stride/offset
  in bytes) and `glEnableVertexAttribArray`. Draws read attribs from the
  array buffer bound at pointer-set time.
- **Textures**: `glGenTextures`/`glBindTexture`/`glTexImage2D`
  (`GL_RGBA`+`GL_UNSIGNED_BYTE`, `GL_RGB`+`GL_UNSIGNED_BYTE`,
  `GL_RGB`+`GL_UNSIGNED_SHORT_5_6_5`) and `glTexParameteri`
  (MIN/MAG filter, WRAP_S/T). Rows upload in GLES order: first byte row is
  `v = 0`, matching GLES texture addressing (no vertical flip).
- **Shaders**: `glCreateShader`/`ShaderSource`/`CompileShader`/
  `GetShaderiv`/`GetShaderInfoLog`, plus `glCreateProgram`/`AttachShader`/
  `LinkProgram`/`GetProgramiv`/`GetProgramInfoLog` (needed to build a
  program). Parsed at link time:
  - `attribute` declarations in the vertex source become locations in
    declaration order (`glGetAttribLocation`); roles are classified by
    name: position (`*position*`, `vPos`, `aPos`, fallback first attribute),
    color (`*color*`), texcoord (`*tex*`, `*uv*`, `st`, `*coord*`).
  - `uniform` declarations become locations in order; `glGetUniformLocation`
    returns the index, `-1` for inactive names.
  - Shader kind: `sampler2D` + `texture2D`/`texture` → `Shader::Textured`;
    `varying` in the fragment shader plus a color attribute →
    `Shader::VertexColor`; otherwise `Shader::Flat` with the fragment vec4
    color uniform (prefers names containing `color`/`colour`/`tint`).
  - Matrix uniform selection at draw: `mat4` named `*mvp*` /
    `*modelviewprojection*`, or `projection * modelview` when both are set,
    else the first `mat4` with a value, else identity. This covers the
    glprobe-style `gl_Position = uMVPMatrix * vPosition;` shader.
- **Uniforms**: `glUniformMatrix4fv` (transpose rejected with
  `GL_INVALID_VALUE` as GLES2 requires), `glUniform4f`, `glUniform1i`,
  `glUniform1f`. Kind mismatches and out-of-range locations set
  `GL_INVALID_OPERATION`; location `-1` is silently ignored.
- **Draws**: `glDrawArrays(mode, first, count)` and
  `glDrawElements(mode, count, type, offset)` (unsigned byte/short/int
  indices read from the element buffer). Position is required; color
  defaults to white and UV to `(0, 0)` when the attribute is disabled.
- **Readback**: `glReadPixels` writes bottom-up rows (GLES convention:
  GL row 0 = framebuffer bottom) in `GL_RGBA` or `GL_RGB` unsigned bytes;
  `rgba()` returns top-down RGBA bytes and `framebuffer()` exposes the m82
  target directly.
- **Errors**: first error is latched until `glGetError()` clears it, with
  `GL_INVALID_ENUM` / `GL_INVALID_VALUE` / `GL_INVALID_OPERATION` used for
  bad enums, bad sizes/handles and missing/unsupported state (e.g. drawing
  without a linked program or without a position attribute array).

## Behavior notes and limits

- The m82 pipeline has no `GL_NOTEQUAL` depth function and no
  `GL_SRC_ALPHA_SATURATE` blend factor; those enums raise
  `GL_INVALID_ENUM`. `GL_FRONT_AND_BACK` cull approximates to back-face
  culling (m82 has single-face `CullMode`).
- Client-side vertex arrays (no buffer bound) are unsupported at draw and
  raise `GL_INVALID_OPERATION`; the VM should always upload through
  `glBufferData`.
- Viewport/scissor rects are passed through in m82 top-left screen
  coordinates (identical to GLES for the common full-window `(0,0,w,h)`
  case; a nonzero y offset is not y-flipped).
- Shader classification is heuristic; unhandled shader math falls back to
  flat color with the color uniform, as planned in `notes/m82-gpu.md`.
- No mipmaps, stencil, MSAA, `glActiveTexture` beyond unit 0, or
  `glBindAttribLocation`; attribute locations are declaration order.

## Tests

`runtime/tests/m82_gles.rs` (run from `runtime/`):

```
cargo test --test m82_gles -j 1
```

Result: 6 passed, 0 failed.

- `clear_and_scissored_clear`: clear color/alpha, scissored clear, depth
  clear, `glReadPixels` RGBA/RGB bottom-up orientation, invalid clear mask
  and readback enums.
- `flat_color_triangle`: glprobe-style vertex/fragment shaders, attribute
  and uniform lookups, identity MVP, orange triangle over cyan background.
- `textured_quad`: 2x2 RGBA texture upload, NEAREST params, interleaved
  stride/offset attribs, triangle strip quad with GLES UV orientation.
- `uniform_matrix_projection`: pixel-space orthographic `uMVPMatrix`
  transform, fan coverage, transpose rejection.
- `vertex_color_indexed_and_state`: vertex-color varying, u16 index buffer,
  scissor, viewport clipping, depth func/mask, blend and cull state mapping.
- `bad_enums_and_program_errors`: latched first error, unsupported enums,
  unknown program/shader handles, no-program draws, bad texture binds and
  parameters, compile/link failure logs, invalid uniform locations and
  attrib pointer arguments.

## VM integration

1. Add `pub mod gles_dispatch;` to `runtime/src/lib.rs` once the shared
   registration point is available.
2. Native `android.opengl.GLES20`/`GLES20`/`GLES11` Java methods dispatch
   to a per-VM `GlesContext` stored alongside the view hierarchy (created
   lazily on `EGL10.eglCreateWindowSurface`/`eglMakeCurrent` with the
   surface size; `eglSwapBuffers` copies `ctx.rgba()` into
   `surface::Surface` / `Framebuffer` for the existing snapshot path).
3. Java `FloatBuffer`/`IntBuffer` arguments map to byte slices passed to
   `gl_buffer_data` and byte offsets from `position()`; direct
   `glVertexAttribPointer` pointers become buffer offsets.
4. `glGetShaderInfoLog`/`glGetProgramInfoLog` return the module's strings;
   shader compile/link status maps to `GL_TRUE`/`GL_FALSE`.
5. `GLSurfaceView.Renderer` callbacks call the same `onSurfaceCreated` /
   `onSurfaceChanged` / `onDrawFrame` flow; `glClear` +
   `glDrawArrays(GL_TRIANGLES, ...)` with the glprobe shader pair renders
   the M6 probe scene (cyan background, orange triangle).
