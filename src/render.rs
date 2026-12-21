use crate::model::{Generation, Mesh, Vertex};
use eframe::egui::{self, TextureId};
use egui_wgpu::RenderState;
use wgpu::{self as gpu, util::DeviceExt};

const COLOR: gpu::TextureFormat = gpu::TextureFormat::Rgba8Unorm;
const DEPTH: gpu::TextureFormat = gpu::TextureFormat::Depth32Float;
const MSAA: u32 = 4;
pub type Rgb = [u8; 3];
pub const DEFAULT_COLORS: [[Rgb; 2]; 2] = [
    [[0, 190, 222], [255, 65, 64]],
    [[27, 199, 255], [255, 89, 55]],
];

pub struct View {
    pub model: Generation,
    pub yaw: f32,
    pub tilt: f32,
    pub zoom: f32,
    pub gap: f32,
    pub colors: [Rgb; 2],
    pub buttons: Option<[Rgb; 2]>,
    pub lighting: u8,
    pub display: bool,
    pub lid: bool,
    pub expanded: bool,
    pub inset: f32,
    pub native: bool,
    pub panes: [[f32; 4]; 6],
}
struct Geometry {
    vertices: gpu::Buffer,
    indices: gpu::Buffer,
    count: u32,
}
struct Targets {
    size: [u32; 2],
    color: gpu::TextureView,
    msaa: gpu::TextureView,
    depth: gpu::TextureView,
    view: gpu::TextureView,
    group: gpu::BindGroup,
    id: TextureId,
}
pub struct Studio {
    state: RenderState,
    data: [Geometry; 2],
    model: gpu::RenderPipeline,
    compose: gpu::RenderPipeline,
    uniform: gpu::Buffer,
    sampler: gpu::Sampler,
    materials: gpu::BindGroup,
    atlas: gpu::TextureView,
    targets: Option<Targets>,
    custom: bool,
    last: Option<[[f32; 4]; 14]>,
}
fn pipeline(d: &gpu::Device, module: &gpu::ShaderModule, geometry: bool) -> gpu::RenderPipeline {
    let (v, f) = if geometry {
        ("mesh", "shade")
    } else {
        ("triangle", "studio")
    };
    let vertex = [gpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<Vertex>() as u64,
        step_mode: gpu::VertexStepMode::Vertex,
        attributes: &gpu::vertex_attr_array![0=>Float32x3,1=>Float32x3,2=>Float32,3=>Float32x2,4=>Float32],
    }];
    d.create_render_pipeline(&gpu::RenderPipelineDescriptor {
        label: Some(f),
        layout: None,
        vertex: gpu::VertexState {
            module,
            entry_point: Some(v),
            buffers: if geometry { &vertex } else { &[] },
            compilation_options: Default::default(),
        },
        primitive: Default::default(),
        depth_stencil: geometry.then_some(gpu::DepthStencilState {
            format: DEPTH,
            depth_write_enabled: true,
            depth_compare: gpu::CompareFunction::LessEqual,
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: gpu::MultisampleState {
            count: if geometry { MSAA } else { 1 },
            ..Default::default()
        },
        fragment: Some(gpu::FragmentState {
            module,
            entry_point: Some(f),
            targets: &[Some(COLOR.into())],
            compilation_options: Default::default(),
        }),
        multiview: None,
        cache: None,
    })
}
fn bind(
    d: &gpu::Device,
    pipe: &gpu::RenderPipeline,
    params: &gpu::Buffer,
    tex: &gpu::TextureView,
    filter: &gpu::Sampler,
    atlas: Option<&gpu::TextureView>,
) -> gpu::BindGroup {
    let mut entries = vec![
        gpu::BindGroupEntry {
            binding: 0,
            resource: params.as_entire_binding(),
        },
        gpu::BindGroupEntry {
            binding: 1,
            resource: gpu::BindingResource::TextureView(tex),
        },
        gpu::BindGroupEntry {
            binding: 2,
            resource: gpu::BindingResource::Sampler(filter),
        },
    ];
    if let Some(a) = atlas {
        entries.push(gpu::BindGroupEntry {
            binding: 3,
            resource: gpu::BindingResource::TextureView(a),
        });
    }
    d.create_bind_group(&gpu::BindGroupDescriptor {
        label: None,
        layout: &pipe.get_bind_group_layout(0),
        entries: &entries,
    })
}
fn photo(state: &RenderState, bytes: &[u8], w: u32, h: u32) -> gpu::TextureView {
    let tex = state.device.create_texture_with_data(
        &state.queue,
        &gpu::TextureDescriptor {
            label: Some("Texture"),
            size: gpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: gpu::TextureDimension::D2,
            format: COLOR,
            usage: gpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        },
        gpu::util::TextureDataOrder::LayerMajor,
        bytes,
    );
    tex.create_view(&Default::default())
}
impl Studio {
    pub fn new(state: RenderState) -> Self {
        let d = &state.device;
        let shader = d.create_shader_module(gpu::include_wgsl!("studio.wgsl"));
        let model = pipeline(d, &shader, true);
        let compose = pipeline(d, &shader, false);
        let uniform = d.create_buffer(&gpu::BufferDescriptor {
            label: Some("Studio"),
            size: 224,
            usage: gpu::BufferUsages::UNIFORM | gpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let sampler = d.create_sampler(&gpu::SamplerDescriptor {
            mag_filter: gpu::FilterMode::Linear,
            min_filter: gpu::FilterMode::Linear,
            ..Default::default()
        });
        let atlas = photo(&state, &crate::decals::markings(), 2048, 1024);
        let materials = bind(
            d,
            &model,
            &uniform,
            &photo(&state, &[0, 0, 0, 255], 1, 1),
            &sampler,
            Some(&atlas),
        );
        let data = [Generation::Switch, Generation::Two].map(|g| {
            let mesh = Mesh::console(g);
            let buf = |usage, contents: &[u8]| {
                d.create_buffer_init(&gpu::util::BufferInitDescriptor {
                    label: Some(g.title()),
                    usage,
                    contents,
                })
            };
            Geometry {
                vertices: buf(
                    gpu::BufferUsages::VERTEX,
                    bytemuck::cast_slice(&mesh.vertices),
                ),
                indices: buf(
                    gpu::BufferUsages::INDEX,
                    bytemuck::cast_slice(&mesh.indices),
                ),
                count: mesh.indices.len() as u32,
            }
        });
        Self {
            state,
            model,
            compose,
            uniform,
            sampler,
            materials,
            atlas,
            data,
            targets: None,
            custom: false,
            last: None,
        }
    }
    pub fn wallpaper(&mut self, img: Option<image::RgbaImage>) {
        self.custom = img.is_some();
        let view = match img {
            Some(i) => photo(&self.state, i.as_raw(), i.width(), i.height()),
            None => photo(&self.state, &[0, 0, 0, 255], 1, 1),
        };
        self.materials = bind(
            &self.state.device,
            &self.model,
            &self.uniform,
            &view,
            &self.sampler,
            Some(&self.atlas),
        );
        self.last = None;
    }
    fn resize(&mut self, size: [u32; 2]) {
        let d = &self.state.device;
        let texture = |format, sample_count| {
            let mut usage = gpu::TextureUsages::RENDER_ATTACHMENT;
            if sample_count == 1 {
                usage |= gpu::TextureUsages::TEXTURE_BINDING;
            }
            d.create_texture(&gpu::TextureDescriptor {
                label: None,
                size: gpu::Extent3d {
                    width: size[0],
                    height: size[1],
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count,
                dimension: gpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
            })
            .create_view(&Default::default())
        };
        let color = texture(COLOR, 1);
        let view = texture(COLOR, 1);
        let mut r = self.state.renderer.write();
        let id = if let Some(old) = self.targets.take() {
            r.update_egui_texture_from_wgpu_texture(d, &view, gpu::FilterMode::Linear, old.id);
            old.id
        } else {
            r.register_native_texture(d, &view, gpu::FilterMode::Linear)
        };
        let group = bind(d, &self.compose, &self.uniform, &color, &self.sampler, None);
        self.targets = Some(Targets {
            size,
            color,
            msaa: texture(COLOR, MSAA),
            depth: texture(DEPTH, MSAA),
            view,
            group,
            id,
        });
        self.last = None;
    }
    pub fn draw(&mut self, area: egui::Vec2, ppp: f32, view: &View) -> TextureId {
        let (w, h) = (area.x.max(1.), area.y.max(1.));
        let scale = ppp.min(2880. / w.max(h));
        let size = [
            (w * scale).round().max(1.) as u32,
            (h * scale).round().max(1.) as u32,
        ];
        if self.targets.as_ref().is_none_or(|t| t.size != size) {
            self.resize(size);
        }
        let t = self
            .targets
            .as_ref()
            .expect("render targets allocated for this frame");
        let (width, height) = view.model.dimensions();
        let stage_w = w - view.inset;
        let shown = if view.expanded {
            (stage_w * 0.84).min(h * 1.64)
        } else {
            (stage_w * 0.80).min((h - 243.).max(255.) * 1.44)
        };
        let px = shown * view.zoom / (width + view.gap * 1.7);
        let rgb = |[r, g, b]: Rgb| [r as f32 / 255., g as f32 / 255., b as f32 / 255., 1.];
        let keys = view.buttons.map(|c| c.map(rgb)).unwrap_or_default();
        let data = [
            [
                2. * px / w,
                2. * px / h,
                if view.expanded { 0.064 } else { 0.008 },
                height * 0.5 * view.tilt.cos().abs() + 16. * view.tilt.sin().abs() + 7.5,
            ],
            [view.yaw, view.tilt, view.gap, view.model.index() as f32],
            {
                let mut c = rgb(view.colors[0]);
                c[3] = view.lid as u8 as f32;
                c
            },
            rgb(view.colors[1]),
            [
                view.lighting as f32,
                view.display as u8 as f32,
                self.custom as u8 as f32,
                width * 0.5 + view.gap,
            ],
            keys[0],
            keys[1],
            [w, h, view.inset / w, view.native as u8 as f32],
            view.panes[0],
            view.panes[1],
            view.panes[2],
            view.panes[3],
            view.panes[4],
            view.panes[5],
        ];
        if self.last.as_ref() == Some(&data) {
            return t.id;
        }
        self.last = Some(data);
        self.state
            .queue
            .write_buffer(&self.uniform, 0, bytemuck::cast_slice(&data));
        let mut encoder = self
            .state
            .device
            .create_command_encoder(&Default::default());
        let draw = &self.data[view.model.index()];
        for first in [true, false] {
            let mut pass = encoder.begin_render_pass(&gpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(gpu::RenderPassColorAttachment {
                    view: if first { &t.msaa } else { &t.view },
                    depth_slice: None,
                    resolve_target: first.then_some(&t.color),
                    ops: gpu::Operations {
                        load: gpu::LoadOp::Clear(gpu::Color::TRANSPARENT),
                        store: if first {
                            gpu::StoreOp::Discard
                        } else {
                            gpu::StoreOp::Store
                        },
                    },
                })],
                depth_stencil_attachment: first.then_some(gpu::RenderPassDepthStencilAttachment {
                    view: &t.depth,
                    depth_ops: Some(gpu::Operations {
                        load: gpu::LoadOp::Clear(1.),
                        store: gpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            if first {
                pass.set_pipeline(&self.model);
                pass.set_bind_group(0, &self.materials, &[]);
                pass.set_vertex_buffer(0, draw.vertices.slice(..));
                pass.set_index_buffer(draw.indices.slice(..), gpu::IndexFormat::Uint32);
                pass.draw_indexed(0..draw.count, 0, 0..2);
            } else {
                pass.set_pipeline(&self.compose);
                pass.set_bind_group(0, &t.group, &[]);
                pass.draw(0..3, 0..1);
            }
        }
        self.state.queue.submit([encoder.finish()]);
        t.id
    }
}
