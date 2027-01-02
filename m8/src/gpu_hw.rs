// SPDX-License-Identifier: GPL-3.0-or-later
//! Hardware GPU backend powered by `wgpu` (DX12 / Vulkan / Metal) plus optional
//! ANGLE (`libEGL` / `libGLESv2`) runtime probing via `libloading`.

use anyhow::{Context, Result};
use std::fs::File;
use std::io::BufWriter;
use std::path::Path;

/// Probe result for optional ANGLE (`libEGL` + `libGLESv2`) binaries on the host.
#[derive(Debug, Clone)]
pub struct AngleProbe {
    pub available: bool,
    pub egl_path: Option<String>,
    pub gles_path: Option<String>,
    pub note: String,
}

impl AngleProbe {
    pub fn probe() -> Self {
        #[cfg(windows)]
        let (egl_names, gles_names) = (["libEGL.dll", "angle_libEGL.dll"], ["libGLESv2.dll", "angle_libGLESv2.dll"]);
        #[cfg(not(windows))]
        let (egl_names, gles_names) = (["libEGL.so", "libEGL.so.1"], ["libGLESv2.so", "libGLESv2.so.2"]);

        let mut found_egl = None;
        for name in egl_names {
            if unsafe { libloading::Library::new(name) }.is_ok() {
                found_egl = Some(name.to_string());
                break;
            }
        }
        let mut found_gles = None;
        for name in gles_names {
            if unsafe { libloading::Library::new(name) }.is_ok() {
                found_gles = Some(name.to_string());
                break;
            }
        }

        let available = found_egl.is_some() && found_gles.is_some();
        let note = if available {
            "ANGLE libEGL/libGLESv2 detected on host".to_string()
        } else {
            "ANGLE DLLs not found on PATH; using wgpu native DX12/Vulkan backend".to_string()
        };
        Self {
            available,
            egl_path: found_egl,
            gles_path: found_gles,
            note,
        }
    }
}

const TRIANGLE_SHADER: &str = r#"
struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) color: vec3<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vid: u32) -> VsOut {
    var positions = array<vec2<f32>, 3>(
        vec2<f32>( 0.0,  0.65),
        vec2<f32>(-0.68, -0.58),
        vec2<f32>( 0.68, -0.58),
    );
    var colors = array<vec3<f32>, 3>(
        vec3<f32>(0.22, 0.94, 0.52), // Android green apex
        vec3<f32>(0.18, 0.58, 1.00), // Electric blue left
        vec3<f32>(1.00, 0.42, 0.24), // Warm coral right
    );
    var out: VsOut;
    out.pos = vec4<f32>(positions[vid], 0.0, 1.0);
    out.color = colors[vid];
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    return vec4<f32>(in.color, 1.0);
}
"#;

pub struct HardwareGpu {
    pub width: u32,
    pub height: u32,
    pub adapter_name: String,
    pub backend_name: String,
    pub device_type: String,
    pub clear_color: [f64; 4],
    pub viewport: [i32; 4],
    pub draw_calls: u64,
    pub swaps: u64,
    device: wgpu::Device,
    queue: wgpu::Queue,
    target: wgpu::Texture,
    target_view: wgpu::TextureView,
    pipeline: wgpu::RenderPipeline,
}

impl HardwareGpu {
    pub fn new(width: u32, height: u32) -> Result<Self> {
        pollster::block_on(Self::new_async(width, height))
    }

    async fn new_async(width: u32, height: u32) -> Result<Self> {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::DX12 | wgpu::Backends::VULKAN | wgpu::Backends::METAL | wgpu::Backends::GL,
            ..Default::default()
        });

        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: None,
                force_fallback_adapter: false,
            })
            .await
            .context("no wgpu hardware adapter found")?;

        let info = adapter.get_info();
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor::default(), None)
            .await
            .context("failed to request wgpu device")?;

        let target = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("m8_offscreen_rgba"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let target_view = target.create_view(&wgpu::TextureViewDescriptor::default());

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("m8_triangle_wgsl"),
            source: wgpu::ShaderSource::Wgsl(TRIANGLE_SHADER.into()),
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("m8_pipeline_layout"),
            bind_group_layouts: &[],
            push_constant_ranges: &[],
        });

        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("m8_triangle_pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        Ok(Self {
            width,
            height,
            adapter_name: info.name,
            backend_name: format!("{:?}", info.backend),
            device_type: format!("{:?}", info.device_type),
            clear_color: [0.05, 0.08, 0.14, 1.0],
            viewport: [0, 0, width as i32, height as i32],
            draw_calls: 0,
            swaps: 0,
            device,
            queue,
            target,
            target_view,
            pipeline,
        })
    }

    pub fn gl_clear_color(&mut self, r: f32, g: f32, b: f32, a: f32) {
        self.clear_color = [r as f64, g as f64, b as f64, a as f64];
    }

    pub fn gl_viewport(&mut self, x: i32, y: i32, w: i32, h: i32) {
        self.viewport = [x, y, w.max(1), h.max(1)];
    }

    pub fn gl_clear(&mut self) {
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("m8_gl_clear"),
        });
        {
            let _pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("m8_clear_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.target_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: self.clear_color[0],
                            g: self.clear_color[1],
                            b: self.clear_color[2],
                            a: self.clear_color[3],
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                occlusion_query_set: None,
                timestamp_writes: None,
            });
        }
        self.queue.submit(Some(encoder.finish()));
    }

    pub fn gl_draw_arrays(&mut self, count: u32) {
        let verts = count.clamp(3, 3);
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("m8_gl_draw"),
        });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("m8_draw_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.target_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                occlusion_query_set: None,
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.pipeline);
            pass.draw(0..verts, 0..1);
        }
        self.queue.submit(Some(encoder.finish()));
        self.draw_calls += 1;
    }

    pub fn egl_swap_buffers(&mut self) {
        self.device.poll(wgpu::Maintain::Wait);
        self.swaps += 1;
    }

    pub fn readback_rgba(&self) -> Result<Vec<u8>> {
        let bytes_per_pixel = 4u32;
        let unpadded_row = self.width * bytes_per_pixel;
        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let padded_row = unpadded_row.div_ceil(align) * align;
        let buffer_size = (padded_row * self.height) as u64;

        let readback = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("m8_readback"),
            size: buffer_size,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("m8_readback_enc"),
        });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &self.target,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_row),
                    rows_per_image: Some(self.height),
                },
            },
            wgpu::Extent3d {
                width: self.width,
                height: self.height,
                depth_or_array_layers: 1,
            },
        );
        self.queue.submit(Some(encoder.finish()));

        let slice = readback.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx.send(res);
        });
        self.device.poll(wgpu::Maintain::Wait);
        rx.recv().context("readback channel closed")?.context("map_async failed")?;

        let mapped = slice.get_mapped_range();
        let mut rgba = Vec::with_capacity((unpadded_row * self.height) as usize);
        for row in 0..self.height {
            let start = (row * padded_row) as usize;
            let end = start + unpadded_row as usize;
            rgba.extend_from_slice(&mapped[start..end]);
        }
        drop(mapped);
        readback.unmap();
        Ok(rgba)
    }

    pub fn save_png(&self, path: &Path) -> Result<(usize, usize)> {
        let rgba = self.readback_rgba()?;
        let total = (self.width * self.height) as usize;
        let non_black = rgba
            .chunks_exact(4)
            .filter(|px| px[0] > 4 || px[1] > 4 || px[2] > 4)
            .count();

        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        let file = File::create(path)?;
        let mut encoder = png::Encoder::new(BufWriter::new(file), self.width, self.height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header()?;
        writer.write_image_data(&rgba)?;
        Ok((non_black, total))
    }
}
