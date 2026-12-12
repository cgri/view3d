use std::sync::Arc;

use anyhow::{bail, Context, Result};
use wgpu::util::DeviceExt;
use winit::window::Window;

use crate::camera::Uniforms;
use crate::mesh::Mesh;

const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

struct GpuMesh {
    positions: wgpu::Buffer,
    normals: Option<wgpu::Buffer>,
    indices: Option<wgpu::Buffer>,
    count: u32,
}

pub struct Renderer {
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    sample_count: u32,
    msaa_view: Option<wgpu::TextureView>,
    depth_view: wgpu::TextureView,
    uniform_buffer: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    shader: wgpu::ShaderModule,
    layout: wgpu::PipelineLayout,
    background: wgpu::RenderPipeline,
    flat: wgpu::RenderPipeline,
    /// Created on first use: most files have no normals.
    smooth: Option<wgpu::RenderPipeline>,
    /// Created on first use; `None` forever if the GPU cannot rasterize lines.
    wire: Option<wgpu::RenderPipeline>,
    supports_wireframe: bool,
    mesh: Option<GpuMesh>,
}

impl Renderer {
    pub fn new(window: Arc<Window>) -> Result<Self> {
        pollster::block_on(Self::new_async(window))
    }

    async fn new_async(window: Arc<Window>) -> Result<Self> {
        // On Windows, OpenGL initialises several times faster than DX12 or Vulkan
        // (about 0.1 s versus 0.6-0.8 s, mostly adapter and swap-chain creation).
        let preferred = if cfg!(windows) {
            wgpu::Backends::GL
        } else {
            wgpu::Backends::PRIMARY
        };
        let preferred = wgpu::Backends::from_env().unwrap_or(preferred);

        let mut found = None;
        for backends in [preferred, wgpu::Backends::all()] {
            let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
                backends,
                ..Default::default()
            });
            let surface = instance.create_surface(window.clone())?;
            let adapter = instance
                .request_adapter(&wgpu::RequestAdapterOptions {
                    power_preference: wgpu::PowerPreference::HighPerformance,
                    compatible_surface: Some(&surface),
                    force_fallback_adapter: false,
                })
                .await;
            if let Some(adapter) = adapter {
                found = Some((surface, adapter));
                break;
            }
        }
        let (surface, adapter) = found.context("no compatible GPU adapter found")?;

        let supports_wireframe = adapter.features().contains(wgpu::Features::POLYGON_MODE_LINE);
        let adapter_limits = adapter.limits();
        let limits = wgpu::Limits {
            max_buffer_size: adapter_limits.max_buffer_size,
            ..wgpu::Limits::downlevel_defaults().using_resolution(adapter_limits)
        };
        let (device, queue) = adapter
            .request_device(
                &wgpu::DeviceDescriptor {
                    label: Some("view3d"),
                    required_features: if supports_wireframe {
                        wgpu::Features::POLYGON_MODE_LINE
                    } else {
                        wgpu::Features::empty()
                    },
                    required_limits: limits,
                    memory_hints: wgpu::MemoryHints::MemoryUsage,
                },
                None,
            )
            .await
            .context("cannot create GPU device")?;

        let size = window.inner_size();
        let caps = surface.get_capabilities(&adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| f.is_srgb())
            .unwrap_or(caps.formats[0]);
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode: wgpu::PresentMode::AutoVsync,
            desired_maximum_frame_latency: 2,
            alpha_mode: caps.alpha_modes[0],
            view_formats: vec![],
        };
        surface.configure(&device, &config);

        let sample_count = if adapter
            .get_texture_format_features(format)
            .flags
            .sample_count_supported(4)
        {
            4
        } else {
            1
        };

        let shader = device.create_shader_module(wgpu::include_wgsl!("shader.wgsl"));
        let uniform_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("uniforms"),
            size: std::mem::size_of::<Uniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &bind_group_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform_buffer.as_entire_binding(),
            }],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[&bind_group_layout],
            push_constant_ranges: &[],
        });

        let (msaa_view, depth_view) = create_targets(&device, &config, sample_count);
        let background = build_pipeline(&device, &layout, &shader, format, sample_count, Kind::Background);
        let flat = build_pipeline(&device, &layout, &shader, format, sample_count, Kind::Flat);

        Ok(Self {
            surface,
            device,
            queue,
            config,
            sample_count,
            msaa_view,
            depth_view,
            uniform_buffer,
            bind_group,
            shader,
            layout,
            background,
            flat,
            smooth: None,
            wire: None,
            supports_wireframe,
            mesh: None,
        })
    }

    pub fn supports_wireframe(&self) -> bool {
        self.supports_wireframe
    }

    pub fn aspect(&self) -> f32 {
        self.config.width as f32 / self.config.height as f32
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        self.config.width = width;
        self.config.height = height;
        self.surface.configure(&self.device, &self.config);
        (self.msaa_view, self.depth_view) = create_targets(&self.device, &self.config, self.sample_count);
    }

    pub fn upload(&mut self, mesh: &Mesh) -> Result<()> {
        self.mesh = None; // free the previous model's memory first
        let max = self.device.limits().max_buffer_size;
        let buffer = |label: &str, bytes: &[u8], usage: wgpu::BufferUsages| -> Result<wgpu::Buffer> {
            if bytes.len() as u64 > max {
                bail!("model too large for the GPU ({} MB {label} buffer)", bytes.len() >> 20);
            }
            Ok(self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(label),
                contents: bytes,
                usage,
            }))
        };

        let positions = buffer("positions", bytemuck::cast_slice(&mesh.positions), wgpu::BufferUsages::VERTEX)?;
        let normals = match &mesh.normals {
            Some(n) => Some(buffer("normals", bytemuck::cast_slice(n), wgpu::BufferUsages::VERTEX)?),
            None => None,
        };
        let indices = match &mesh.indices {
            Some(i) => Some(buffer("indices", bytemuck::cast_slice(i), wgpu::BufferUsages::INDEX)?),
            None => None,
        };
        let count = mesh.indices.as_ref().map_or(mesh.positions.len(), Vec::len) as u32;

        if normals.is_some() && self.smooth.is_none() {
            self.smooth = Some(self.pipeline(Kind::Smooth));
        }
        self.mesh = Some(GpuMesh {
            positions,
            normals,
            indices,
            count,
        });
        Ok(())
    }

    fn pipeline(&self, kind: Kind) -> wgpu::RenderPipeline {
        build_pipeline(&self.device, &self.layout, &self.shader, self.config.format, self.sample_count, kind)
    }

    pub fn render(&mut self, uniforms: &Uniforms, wireframe: bool) {
        let frame = match self.surface.get_current_texture() {
            Ok(frame) => frame,
            Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
                self.surface.configure(&self.device, &self.config);
                return;
            }
            Err(e) => {
                eprintln!("frame skipped: {e}");
                return;
            }
        };
        let wireframe = wireframe && self.supports_wireframe;
        if wireframe && self.wire.is_none() {
            self.wire = Some(self.pipeline(Kind::Wire));
        }

        self.queue.write_buffer(&self.uniform_buffer, 0, bytemuck::bytes_of(uniforms));
        let frame_view = frame.texture.create_view(&Default::default());
        let mut encoder = self.device.create_command_encoder(&Default::default());
        {
            let (view, resolve_target, store) = match &self.msaa_view {
                Some(msaa) => (msaa, Some(&frame_view), wgpu::StoreOp::Discard),
                None => (&frame_view, None, wgpu::StoreOp::Store),
            };
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    resolve_target,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_bind_group(0, &self.bind_group, &[]);
            pass.set_pipeline(&self.background);
            pass.draw(0..3, 0..1);

            if let Some(mesh) = &self.mesh {
                let draw = |pass: &mut wgpu::RenderPass| match &mesh.indices {
                    Some(indices) => {
                        pass.set_index_buffer(indices.slice(..), wgpu::IndexFormat::Uint32);
                        pass.draw_indexed(0..mesh.count, 0, 0..1);
                    }
                    None => pass.draw(0..mesh.count, 0..1),
                };
                pass.set_vertex_buffer(0, mesh.positions.slice(..));
                match (&mesh.normals, &self.smooth) {
                    (Some(normals), Some(smooth)) => {
                        pass.set_pipeline(smooth);
                        pass.set_vertex_buffer(1, normals.slice(..));
                    }
                    _ => pass.set_pipeline(&self.flat),
                }
                draw(&mut pass);
                if let (true, Some(wire)) = (wireframe, &self.wire) {
                    pass.set_pipeline(wire);
                    draw(&mut pass);
                }
            }
        }
        self.queue.submit([encoder.finish()]);
        frame.present();
    }
}

fn create_targets(
    device: &wgpu::Device,
    config: &wgpu::SurfaceConfiguration,
    sample_count: u32,
) -> (Option<wgpu::TextureView>, wgpu::TextureView) {
    let target = |format, label| {
        device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: config.width,
                    height: config.height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            })
            .create_view(&Default::default())
    };
    let msaa = (sample_count > 1).then(|| target(config.format, "msaa"));
    (msaa, target(DEPTH_FORMAT, "depth"))
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Background,
    Flat,
    Smooth,
    Wire,
}

fn build_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    format: wgpu::TextureFormat,
    sample_count: u32,
    kind: Kind,
) -> wgpu::RenderPipeline {
    let position = wgpu::VertexBufferLayout {
        array_stride: 12,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &wgpu::vertex_attr_array![0 => Float32x3],
    };
    let normal = wgpu::VertexBufferLayout {
        array_stride: 12,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &wgpu::vertex_attr_array![1 => Float32x3],
    };
    let (vs, fs, buffers) = match kind {
        Kind::Background => ("vs_bg", "fs_bg", vec![]),
        Kind::Flat => ("vs_flat", "fs_mesh", vec![position]),
        Kind::Smooth => ("vs_smooth", "fs_mesh", vec![position, normal]),
        Kind::Wire => ("vs_flat", "fs_line", vec![position]),
    };
    let depth_stencil = wgpu::DepthStencilState {
        format: DEPTH_FORMAT,
        depth_write_enabled: matches!(kind, Kind::Flat | Kind::Smooth),
        depth_compare: match kind {
            Kind::Background => wgpu::CompareFunction::Always,
            _ => wgpu::CompareFunction::LessEqual,
        },
        stencil: Default::default(),
        // Push filled triangles back slightly so the wireframe overlay wins the depth test.
        bias: match kind {
            Kind::Flat | Kind::Smooth => wgpu::DepthBiasState {
                constant: 2,
                slope_scale: 1.0,
                clamp: 0.0,
            },
            _ => Default::default(),
        },
    };
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: None,
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some(vs),
            compilation_options: Default::default(),
            buffers: &buffers,
        },
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            polygon_mode: if kind == Kind::Wire {
                wgpu::PolygonMode::Line
            } else {
                wgpu::PolygonMode::Fill
            },
            cull_mode: None,
            ..Default::default()
        },
        depth_stencil: Some(depth_stencil),
        multisample: wgpu::MultisampleState {
            count: sample_count,
            ..Default::default()
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some(fs),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        multiview: None,
        cache: None,
    })
}
