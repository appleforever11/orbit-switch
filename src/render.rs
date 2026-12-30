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
    [[27, 199, 255], [255, 103, 41]],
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
// The USB screen has its own binding so a disconnect never discards a
// personalized wallpaper. Consecutive frames reuse both the texture and
// its bind group, including while the user spins the model.
struct LiveDisplay {
    texture: gpu::Texture,
    materials: gpu::BindGroup,
    sequence: Option<u64>,
}

fn stream_size(image: &egui::ColorImage, limit: u32) -> Option<gpu::Extent3d> {
    let [w, h] = image.size;
    if w == 0
        || h == 0
        || w > limit.min(3840) as usize
        || h > limit.min(2160) as usize
        || w.checked_mul(h)? != image.pixels.len()
    {
        return None;
    }
    Some(gpu::Extent3d {
        width: w as u32,
        height: h as u32,
        depth_or_array_layers: 1,
    })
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
    live: Option<LiveDisplay>,
    #[cfg(test)]
    pub(crate) detail_center: Option<[f32; 2]>,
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
            live: None,
            #[cfg(test)]
            detail_center: None,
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
                #[cfg(test)]
                {
                    usage |= gpu::TextureUsages::COPY_SRC;
                }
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
    pub fn eclipse_live(&self) -> bool {
        self.live.is_some()
    }

    pub fn clear_eclipse_live(&mut self) {
        if self.live.take().is_some() {
            self.last = None;
        }
    }

    fn update_display(&mut self, frame: Option<(u64, &egui::ColorImage)>) {
        let Some((seq, image)) = frame else {
            self.clear_eclipse_live();
            return;
        };
        let Some(size) = stream_size(image, self.state.device.limits().max_texture_dimension_2d)
        else {
            self.clear_eclipse_live();
            return;
        };
        if self
            .live
            .as_ref()
            .is_none_or(|display| display.texture.size() != size)
        {
            let d = &self.state.device;
            let texture = d.create_texture(&gpu::TextureDescriptor {
                label: Some("Eclipse live USB display"),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: gpu::TextureDimension::D2,
                format: COLOR,
                usage: gpu::TextureUsages::TEXTURE_BINDING | gpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            let materials = bind(
                d,
                &self.model,
                &self.uniform,
                &texture.create_view(&Default::default()),
                &self.sampler,
                Some(&self.atlas),
            );
            self.live = Some(LiveDisplay {
                texture,
                materials,
                sequence: None,
            });
        }
        let live = self.live.as_mut().expect("allocated live display");
        if live.sequence == Some(seq) {
            return;
        }
        self.state.queue.write_texture(
            live.texture.as_image_copy(),
            bytemuck::cast_slice(&image.pixels),
            gpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4 * size.width),
                rows_per_image: Some(size.height),
            },
            size,
        );
        live.sequence = Some(seq);
        // An unchanged camera still needs a draw for every fresh frame.
        self.last = None;
    }

    /// Eclipse draws the actual model onto a transparent surface. Its screen
    /// follows the same mesh UVs and depth testing at every angle.
    pub fn draw_eclipse(
        &mut self,
        area: egui::Vec2,
        ppp: f32,
        view: &View,
        frame: Option<(u64, &egui::ColorImage)>,
    ) -> TextureId {
        self.update_display(frame.filter(|_| view.display && view.model == Generation::Two));
        self.render(area, ppp, view, true)
    }

    pub fn draw(&mut self, area: egui::Vec2, ppp: f32, view: &View) -> TextureId {
        self.clear_eclipse_live();
        self.render(area, ppp, view, false)
    }

    fn render(&mut self, area: egui::Vec2, ppp: f32, view: &View, eclipse: bool) -> TextureId {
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
        let px = if eclipse {
            (w * 0.87 / (width + view.gap * 1.92)).min(h * 0.713 / height) * view.zoom
        } else {
            let shown = if view.expanded {
                (stage_w * 0.84).min(h * 1.64)
            } else {
                (stage_w * 0.80).min((h - 243.).max(255.) * 1.44)
            };
            shown * view.zoom / (width + view.gap * 1.7)
        };
        let rgb = |[r, g, b]: Rgb| [r as f32 / 255., g as f32 / 255., b as f32 / 255., 1.];
        let keys = view.buttons.map(|c| c.map(rgb)).unwrap_or_default();
        let data = [
            [
                2. * px / w,
                2. * px / h,
                if eclipse {
                    0.
                } else if view.expanded {
                    0.064
                } else {
                    0.008
                },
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
                if self.eclipse_live() {
                    2.
                } else {
                    self.custom as u8 as f32
                },
                width * 0.5 + view.gap,
            ],
            keys[0],
            keys[1],
            [
                w,
                h,
                if eclipse { 0. } else { view.inset / w },
                if eclipse {
                    2.
                } else {
                    view.native as u8 as f32
                },
            ],
            view.panes[0],
            view.panes[1],
            view.panes[2],
            view.panes[3],
            view.panes[4],
            view.panes[5],
        ];
        // Offscreen close-ups use an off-axis projection of the real mesh.
        #[cfg(test)]
        let data = {
            let mut data = data;
            if let Some([x, y]) = self.detail_center {
                data[7][2] = -x * data[0][0];
                data[0][2] = -y * data[0][1];
            }
            data
        };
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
        // In the gallery the mirrored instance and studio backdrop require
        // composition. Resolve Eclipse straight into the registered texture
        // to preserve premultiplied MSAA edges with no second full-size pass.
        let materials = self
            .live
            .as_ref()
            .map_or(&self.materials, |live| &live.materials);
        for first in [true, false] {
            if eclipse && !first {
                break;
            }
            let mut pass = encoder.begin_render_pass(&gpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(gpu::RenderPassColorAttachment {
                    view: if first { &t.msaa } else { &t.view },
                    depth_slice: None,
                    resolve_target: first.then_some(if eclipse { &t.view } else { &t.color }),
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
                pass.set_bind_group(0, materials, &[]);
                pass.set_vertex_buffer(0, draw.vertices.slice(..));
                pass.set_index_buffer(draw.indices.slice(..), gpu::IndexFormat::Uint32);
                pass.draw_indexed(0..draw.count, 0, u32::from(eclipse)..2);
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

#[cfg(test)]
mod eclipse_tests {
    use super::*;

    #[test]
    fn live_frame_layout_is_top_down_rgba() {
        let im = egui::ColorImage::from_rgb([1, 2], &[255, 0, 0, 0, 0, 255]);
        let size = stream_size(&im, 2048).unwrap();
        assert_eq!((size.width, size.height), (1, 2));
        let bytes: &[u8] = bytemuck::cast_slice(&im.pixels);
        assert_eq!(bytes, &[255, 0, 0, 255, 0, 0, 255, 255]);
    }

    #[test]
    fn invalid_or_oversize_frames_never_reach_gpu() {
        let mut im = egui::ColorImage::from_rgb([1, 1], &[3, 4, 5]);
        for bad_size in [
            [0, 0],
            [3841, 1],
            [1, 2161],
            [usize::MAX, usize::MAX],
            [2, 2],
        ] {
            im.size = bad_size;
            assert!(stream_size(&im, 4096).is_none());
        }
        im.size = [1, 1];
        assert!(stream_size(&im, 0).is_none());
    }

    // Exercise the real shader and read pixels from its resolved render target.
    // Offscreen only. No OS window, USB device or capture permission is used.
    #[test]
    #[ignore = "requires a WGPU graphics adapter"]
    fn eclipse_gpu_readback() -> anyhow::Result<()> {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        let instance = gpu::Instance::new(&Default::default());
        let state = rt.block_on(RenderState::create(
            &Default::default(),
            &instance,
            None,
            Default::default(),
        ))?;
        let mut studio = Studio::new(state.clone());
        let area = egui::vec2(640., 320.);
        let view = View {
            model: Generation::Two,
            yaw: 0.,
            tilt: 0.145,
            zoom: 1.,
            gap: 0.,
            colors: DEFAULT_COLORS[1],
            buttons: None,
            lighting: 3,
            display: true,
            lid: false,
            expanded: true,
            inset: 0.,
            native: false,
            panes: [[0.; 4]; 6],
        };
        let read = |renderer: &Studio| -> anyhow::Result<Vec<[u8; 4]>> {
            let out = renderer.targets.as_ref().unwrap().view.texture();
            let device = &state.device;
            let mut cmd = device.create_command_encoder(&Default::default());
            let buffer = device.create_buffer(&gpu::BufferDescriptor {
                label: None,
                size: 640 * 320 * 4,
                usage: gpu::BufferUsages::COPY_DST | gpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
            cmd.copy_texture_to_buffer(
                out.as_image_copy(),
                gpu::TexelCopyBufferInfo {
                    buffer: &buffer,
                    layout: gpu::TexelCopyBufferLayout {
                        bytes_per_row: Some(640 * 4),
                        ..Default::default()
                    },
                },
                out.size(),
            );
            state.queue.submit([cmd.finish()]);
            let (tx, rx) = std::sync::mpsc::channel();
            buffer.slice(..).map_async(gpu::MapMode::Read, move |r| {
                let _ = tx.send(r);
            });
            device.poll(gpu::PollType::wait_indefinitely())?;
            rx.recv()??;
            let pixels = bytemuck::cast_slice(&buffer.slice(..).get_mapped_range()).to_vec();
            Ok(pixels)
        };
        studio.wallpaper(Some(image::RgbaImage::from_pixel(
            2,
            2,
            image::Rgba([20, 35, 90, 255]),
        )));
        let original = studio.draw_eclipse(area, 1., &view, None);
        let wallpaper = read(&studio)?;
        assert_eq!(wallpaper[0], [0; 4]);
        let mut frame = egui::ColorImage::filled([160, 90], egui::Color32::BLACK);
        let colors = [
            egui::Color32::RED,
            egui::Color32::GREEN,
            egui::Color32::BLUE,
            egui::Color32::WHITE,
        ];
        for (i, pixel) in frame.pixels.iter_mut().enumerate() {
            *pixel = colors[usize::from(i % 160 >= 80) + 2 * usize::from(i / 160 >= 45)];
        }
        assert_eq!(
            original,
            studio.draw_eclipse(area, 1., &view, Some((0, &frame)))
        );
        let first = read(&studio)?;
        for (color, idx) in colors.iter().zip([
            110 * 640 + 220,
            110 * 640 + 420,
            210 * 640 + 220,
            210 * 640 + 420,
        ]) {
            assert_eq!(first[idx], color.to_array());
        }
        assert_eq!(first[0], [0; 4]);
        let texture = studio.live.as_ref().unwrap().texture.clone();
        frame.pixels.fill(egui::Color32::from_rgb(23, 39, 97));
        studio.draw_eclipse(area, 1., &view, Some((1, &frame)));
        assert_eq!(texture, studio.live.as_ref().unwrap().texture);
        assert_eq!(read(&studio)?[110 * 640 + 220], [23, 39, 97, 255]);
        let wide = egui::ColorImage::filled([300, 50], egui::Color32::WHITE);
        studio.draw_eclipse(area, 1., &view, Some((2, &wide)));
        let letterbox = read(&studio)?;
        assert_ne!(texture, studio.live.as_ref().unwrap().texture);
        assert_eq!(letterbox[110 * 640 + 220], [0, 0, 0, 255]);
        assert_eq!(letterbox[160 * 640 + 320], [255; 4]);
        studio.draw_eclipse(area, 1., &view, None);
        assert!(!studio.eclipse_live());
        assert_eq!(read(&studio)?, wallpaper);
        studio.draw(area, 1., &view);
        assert_eq!(read(&studio)?[0][3], 255);
        Ok(())
    }
}

#[cfg(test)]
impl Studio {
    pub(crate) fn isolate_right(&mut self) {
        let m = Mesh::isolated_right();
        let buffer = |usage, contents: &[u8]| {
            self.state
                .device
                .create_buffer_init(&gpu::util::BufferInitDescriptor {
                    label: Some("Isolated right controller"),
                    usage,
                    contents,
                })
        };
        self.data[1] = Geometry {
            vertices: buffer(gpu::BufferUsages::VERTEX, bytemuck::cast_slice(&m.vertices)),
            indices: buffer(gpu::BufferUsages::INDEX, bytemuck::cast_slice(&m.indices)),
            count: m.indices.len() as u32,
        };
        self.last = None;
    }
}
