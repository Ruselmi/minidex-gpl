# ANGLE GLES 3.2 expansion — integration notes

Owned files:
- `m8/src/angle_gles.rs`
- `m8/tests/m8_angle_next.rs`
- `m8/notes/angle-next.md` (this file)

All additions to `AngleGles` are additive; every pre-existing method signature is unchanged, so
`hle_thunks.rs`, `live_window.rs`, `arm64_jit.rs`, `lib.rs` and `m8run.rs` build as-is.

## What was added in `angle_gles.rs`

### Shader stages and uniform blocks
- `ShaderStage { Vertex, Fragment, Compute }` with `gl_enum()`, `from_gl_enum()`,
  `gles_version()` (`Compute` => ES 3.1) and `name()`.
- `compile_shader_stage(stage, src) -> Result<u32>` — compiles one stage, reports the GLSL
  info log, deletes the shader on failure and drains GL errors.
- `build_program(&[(stage, src)])` / `build_program_bound(sources, &[(name, location)])` —
  compile + attach + optional `glBindAttribLocation` + link, cleaning up shaders/programs on
  any failure.
- `get_or_build_program(cache_key, sources)` + `cached_program(key)`: program cache keyed by
  caller string; cleared on context recovery.
- Uniform blocks: `gl_get_active_uniform_block_iv`, `uniform_block_size(program, name)`,
  `bind_uniform_block(program, name, binding)` (resolves the block index and fails when the
  block is absent), `bind_uniform_buffer_data(binding, bytes)`.
- Uniform arrays: `gl_uniform_1fv/2fv/3fv/4fv`, `gl_uniform_1iv/4iv`, `gl_uniform_matrix_3fv`.

### VAO / EBO persistence and instancing
- No new object model: VAO state is kept by ANGLE; exposed helpers are `gl_gen_vertex_arrays`,
  `gl_bind_vertex_array`, `gl_delete_vertex_arrays`, plus new `gl_disable_vertex_attrib_array`.
- `gl_bind_buffer(GL_ELEMENT_ARRAY_BUFFER, ebo)` records the EBO in the bound VAO; query it
  with `gl_get_integerv(0x8895)`. `gl_get_buffer_parameteriv(target, GL_BUFFER_SIZE/USAGE)`.
- Instanced draws already existed (`gl_draw_arrays_instanced`, `gl_draw_elements_instanced`,
  `gl_vertex_attrib_divisor`) and are now covered by tests.

### FBO / readback
- `fbo_complete(target)`, `create_color_fbo(w, h, internal_format) -> Result<(fbo, texture)>`
  (binds the FBO, verifies completeness, cleans up on failure),
  `attach_depth_renderbuffer(w, h, format)` (auto-picks `GL_DEPTH_ATTACHMENT` or
  `GL_DEPTH_STENCIL_ATTACHMENT`), `gl_delete_renderbuffers`.
- `gl_read_pixels_into(x, y, w, h, format, ty, &mut [u8]) -> Result<()>` validates the buffer
  size with `pixel_format_bytes()`, finishes, reads and checks GL errors.
- `readback_rgba_region(x, y, w, h, flip) -> Result<Vec<u8>>`, `readback_fbo_rgba(w, h)`,
  `readback_rgba_checked()` (default framebuffer, flipped to PNG order).
- `GL_PACK_ALIGNMENT`/`GL_UNPACK_ALIGNMENT` are set to 1 at context creation (non-multiple-of-4
  widths now read back correctly); `gl_pixel_store_i` and `gl_read_buffer` re-expose both.
- `readback_rgba()` / `save_png()` keep their old signatures.

### Texture formats and compressed textures
- Constants for sized internal formats (`GL_R8`, `GL_RG8`, `GL_RGB8`, `GL_RGBA8`,
  `GL_SRGB8_ALPHA8`, `GL_R16F`, `GL_RG16F`, `GL_RGBA16F`, `GL_R32F`, `GL_RGBA32F`,
  `GL_RGB10_A2`, `GL_DEPTH_COMPONENT16/24`, `GL_DEPTH24_STENCIL8`), pixel types and
  ETC1/ETC2/EAC/ASTC compressed enums.
- `internal_format_layout(fmt) -> Option<(format, type, bytes_per_pixel)>`.
- `compressed_format_info(fmt) -> Option<CompressedBlock>` and
  `compressed_image_size(fmt, w, h) -> Option<usize>` (block padding rules).
- `upload_texture_2d(w, h, internal_format, pixels)` — size-validated upload with NEAREST /
  CLAMP_TO_EDGE defaults; `upload_compressed_texture_2d(w, h, format, data)` — validates the
  block layout size.
- New entry points: `gl_tex_sub_image_2d`, `gl_compressed_tex_sub_image_2d`,
  `gl_tex_parameterf`, `gl_tex_parameterfv`, `gl_get_tex_parameteriv`,
  `supported_compressed_formats()`, `supports_compressed_format(fmt)`.

### glGet* and error checking
- `gl_get_floatv`, `gl_get_booleanv`, `gl_get_string_i` (`glGetStringi`),
  `gl_get_integer_i_v` (`glGetIntegeri_v`), `gl_get_integerv_n(pname, n)`,
  `gl_get_buffer_parameteriv`, `gl_get_tex_parameteriv`.
- `extensions()` / `has_extension(name)` (uses `GL_NUM_EXTENSIONS` + `glGetStringi` on ES 3.0+,
  falls back to the `GL_EXTENSIONS` string).
- `AngleGles::error_name(code)`, `drain_gl_errors()`, `check_gl_error(site)`,
  `clear_gl_errors()`.

### Context loss / recovery
- `is_context_lost()`, `mark_context_lost()`, `simulate_context_loss()` (test hook),
  `check_context_health()` (polls `eglGetError` for `EGL_CONTEXT_LOST`).
- `egl_swap_buffers()` now inspects the EGL result and marks the context lost on
  `EGL_CONTEXT_LOST` instead of silently ignoring a failed swap.
- `recover()` tears down and recreates the EGL context/surface on the existing display
  (window or pbuffer), reapplies swap interval, pixel-store state, viewport and version
  strings, clears the program cache and bumps `recoveries`. `recover_if_lost() -> Result<bool>`
  is the call site for the frame loop. `context_lost_events` / `recoveries` are counters.

### GLES 2.0/3.0/3.1/3.2 HLE thunk mapping
- `GlesVersion { Es20, Es30, Es31, Es32 }` (ordered) with `from_pair`, `label`, `number`,
  `glsl_preamble`; `parse_gles_version("OpenGL ES 3.2 ...")`.
- `GLES_THUNKS: &[GlesThunkSpec { name, version }]` — ~290 `gl*` entry points tagged with their
  minimum feature level (ES 2.0 core, ES 3.0 core, ES 3.1 compute/SSBO/image, ES 3.2
  debug/blend/robustness). `gles_thunk_version(symbol)` and `gles_thunks_at_most(version)`.
- `AngleGles::gles_feature_level()`, `gles_version()`, `supports_gles(major, minor)`,
  `supports_thunk(symbol)` (table version <= context version AND entry point loaded).
- `dispatch_gles(symbol, &[GlesArg]) -> Result<u64>` — table-driven dispatcher that maps
  thunk names to `AngleGles` calls, gates 3.1/3.2-only symbols on the live context version and
  rejects unknown/unloaded symbols. `GlesArg` models pointers as `Str`/`Bytes` payloads;
  pointer-out arguments are returned as `Int`/`UInt` values (e.g. generated id).

## Integration notes for `hle_thunks.rs` (peer-owned, not modified here)
1. Replace the hand-written `angle.map(...)` arms incrementally with `dispatch_gles`; or keep
   the match and add the missing arms that now have backing methods (`glTexSubImage2D`,
   `glGetStringi`, `glGetIntegeri_v`, `glGetFloatv`, `glGetBooleanv`, `glReadBuffer`,
   `glBlendColor`, `glBlendEquation`, `glBindAttribLocation`, `glDisableVertexAttribArray`,
   `glDeleteRenderbuffers`, `glGetTexParameteriv`, `glPixelStorei`, `glGetActiveUniformBlockiv`,
   uniform array uploads).
2. Use `supports_thunk(name)` before exposing a symbol through the GOT so a GLES 3.0 context
   does not advertise GLES 3.1/3.2 entry points (games probe them).
3. In the frame loop / `eglSwapBuffers` handler: after `a.egl_swap_buffers()` check
   `a.is_context_lost()`; if lost, call `a.recover_if_lost()` and rebuild GL objects through
   `build_program`/cache + `upload_texture_2d`.
4. For guest readback, use `gl_read_pixels_into` with the guest buffer size so mismatched
   sizes surface as an error instead of a driver crash.

## Tests (`m8/tests/m8_angle_next.rs`)
10 tests; live-driver tests skip cleanly when ANGLE cannot be loaded and are serialized with a
process-wide mutex (parallel pbuffer contexts on separate threads make ANGLE's D3D11 backend
report device-lost). Verified on this machine against ANGLE GLES 3.2 (D3D11):

- `gles_version_parsing_and_feature_levels` — pure logic.
- `gles_thunk_table_is_versioned_and_monotonic` — table covers every GLES symbol currently in
  `hle_thunks.rs`, ordering across ES 2.0/3.0/3.1/3.2.
- `compressed_and_pixel_format_tables` — ETC1/ETC2/EAC/ASTC block sizes, pixel formats.
- `shader_stages_program_cache_and_uniform_blocks` — uniform block + UBO upload, mat3/vec4/int
  uniforms, program cache, compile-error paths, compute stage gated on ES 3.1.
- `vao_ebo_persistence_and_instanced_draws` — VAO attribute/EBO capture, EBO per-VAO query,
  rebinding, 2-instance divisor draw, plain VAO draw.
- `fbo_attachments_and_checked_readback` — RGBA8 + depth-stencil FBO, readback, sub-region,
  RGBA16F float readback, rejected undersized/invalid reads.
- `texture_formats_subimage_and_compressed_paths` — R8/RG8/RGBA16F uploads, sub-image,
  tex parameter round-trip, textured ES 3.0 draw, ETC2 uploads for advertised formats.
- `gl_get_queries_and_error_checking` — GL_MAX_TEXTURE_SIZE, major/minor, extensions,
  glGetStringi, GL_INVALID_ENUM / GL_INVALID_VALUE / error names.
- `context_loss_and_recovery_rerenders` — simulate loss, health check, recover, rebuild, redraw.
- `hle_thunk_dispatcher_drives_full_pipeline_and_gates_versions` — full pipeline through
  `dispatch_gles`, version gating and unknown-symbol rejection.

### Build environment note
`cargo test` in `m8/` currently fails before reaching this crate's code: `m8/Cargo.toml` gained
a `rustls` dependency (peer work) whose `ring` build script invokes `gcc`, and `gcc` in this
environment exits 1 on any compile. The new module + test file were therefore compiled and run
via a scratch crate (`~/.capy/work/angle_check`) that includes the same two files with
`anyhow`, `libloading`, `png` only. Once `ring`/gcc builds again, run
`cargo test --test m8_angle_next` from `m8/` as usual.
