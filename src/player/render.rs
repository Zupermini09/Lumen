//! Puts the newest picture on screen: uploads its planes to the GPU and lets a shader do the colour work.

use std::sync::Arc;

use eframe::egui;
use eframe::wgpu;
use egui_wgpu::{CallbackResources, CallbackTrait, ScreenDescriptor};

use super::frames::{Frame, FrameSink, PixelFormat};
use super::{Transfer, VideoHint};

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Params {
    mode: [u32; 4],
    used: [f32; 2],
    pixel: [f32; 2],
}

/// Lives in egui's callback resources for the life of the window.
pub struct VideoRenderer {
    pipeline: wgpu::RenderPipeline,
    bind_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    params: wgpu::Buffer,
    picture: Option<Picture>,
    /// The picture small and out of focus, for the glass that lies on top of it.
    soft: wgpu::TextureView,
    soft_pipeline: wgpu::RenderPipeline,
}

const SOFT_SIZE: (u32, u32) = (64, 36);

struct Picture {
    textures: Vec<wgpu::Texture>,
    bind: wgpu::BindGroup,
    width: u32,
    height: u32,
    format: PixelFormat,
    padded: (u32, u32),
    /// The sink the picture came from: a picture of the previous video must not show up in the next one.
    owner: usize,
}

impl VideoRenderer {
    pub fn new(device: &wgpu::Device, target: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("video"),
            source: wgpu::ShaderSource::Wgsl(include_str!("video.wgsl").into()),
        });
        let texture = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let bind_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("video"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                texture(2),
                texture(3),
                texture(4),
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("video"),
            bind_group_layouts: &[Some(&bind_layout)],
            ..Default::default()
        });
        let pipeline = |entry, target: wgpu::TextureFormat| device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("video"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState { module: &shader, entry_point: Some("vertex"), compilation_options: Default::default(), buffers: &[] },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                targets: &[Some(target.into())],
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        // The format egui wants for textures it did not make itself.
        let soft_format = wgpu::TextureFormat::Rgba8Unorm;
        let (pipeline, soft_pipeline) = (pipeline("fragment", target), pipeline("soft", soft_format));
        let soft = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("video out of focus"),
            size: wgpu::Extent3d { width: SOFT_SIZE.0, height: SOFT_SIZE.1, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: soft_format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let soft = soft.create_view(&Default::default());
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("video"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let params = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("video"),
            size: size_of::<Params>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self { pipeline, bind_layout, sampler, params, picture: None, soft, soft_pipeline }
    }

    /// What `glass` shows of the video.
    pub fn soft(&self) -> &wgpu::TextureView {
        &self.soft
    }

    fn upload(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, frame: &Frame, owner: usize) {
        let layout = &frame.layout;
        let (texel, texture_format, planes) = match layout.format {
            PixelFormat::I420 => (1, wgpu::TextureFormat::R8Unorm, 3),
            PixelFormat::I420P10 => (2, wgpu::TextureFormat::Rg8Unorm, 3),
            PixelFormat::Rgbx => (4, wgpu::TextureFormat::Rgba8Unorm, 1),
        };
        let extent = |plane: usize| wgpu::Extent3d {
            width: (layout.pitches[plane] / texel) as u32,
            height: layout.lines[plane] as u32,
            depth_or_array_layers: 1,
        };
        let same = |p: &Picture| p.width == layout.width && p.height == layout.height && p.format == layout.format;
        if !self.picture.as_ref().is_some_and(same) {
            let textures: Vec<_> = (0..planes)
                .map(|plane| {
                    device.create_texture(&wgpu::TextureDescriptor {
                        label: Some("video plane"),
                        size: extent(plane),
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        format: texture_format,
                        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                        view_formats: &[],
                    })
                })
                .collect();
            let views: Vec<_> = (0..3).map(|i| textures[i.min(planes - 1)].create_view(&Default::default())).collect();
            let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("video"),
                layout: &self.bind_layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: self.params.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&views[0]) },
                    wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(&views[1]) },
                    wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(&views[2]) },
                ],
            });
            let size = extent(0);
            self.picture =
                Some(Picture { textures, bind, width: layout.width, height: layout.height, format: layout.format, padded: (size.width, size.height), owner });
        }
        let picture = self.picture.as_mut().unwrap();
        picture.owner = owner;
        for (plane, texture) in picture.textures.iter().enumerate() {
            let start = layout.offset(plane);
            queue.write_texture(
                texture.as_image_copy(),
                &frame.buffer.as_slice()[start..start + layout.pitches[plane] * layout.lines[plane]],
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(layout.pitches[plane] as u32), rows_per_image: None },
                extent(plane),
            );
        }
    }
}

struct VideoPaint {
    sink: Arc<FrameSink>,
    hint: VideoHint,
    /// Height on screen in pixels.
    shown: f32,
}

impl VideoPaint {
    fn owner(&self) -> usize {
        Arc::as_ptr(&self.sink) as usize
    }
}

impl CallbackTrait for VideoPaint {
    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        _screen: &ScreenDescriptor,
        encoder: &mut wgpu::CommandEncoder,
        resources: &mut CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        let Some(renderer) = resources.get_mut::<VideoRenderer>() else { return Vec::new() };
        if let Some(frame) = self.sink.take() {
            renderer.upload(device, queue, &frame, self.owner());
            self.sink.recycle(frame.buffer);
        }
        if let Some(picture) = &renderer.picture {
            let (w, h) = (picture.width as f32, picture.height as f32);
            let kind = match picture.format {
                PixelFormat::Rgbx => 0,
                PixelFormat::I420 => 1,
                PixelFormat::I420P10 => 2,
            };
            let transfer = match self.hint.transfer {
                Transfer::Sdr => 0,
                Transfer::Pq => 1,
                Transfer::Hlg => 2,
            };
            // Standard definition uses the older colour matrix.
            let matrix = if self.hint.bt2020 { 1 } else { 2 * u32::from(picture.height <= 576 && picture.width <= 1024) };
            let params = Params {
                mode: [kind, transfer, matrix, u32::from(h > self.shown * 1.3)],
                used: [w / picture.padded.0 as f32, h / picture.padded.1 as f32],
                pixel: [1.0 / w, 1.0 / h],
            };
            queue.write_buffer(&renderer.params, 0, bytemuck::bytes_of(&params));
        }
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("video out of focus"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &renderer.soft,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
            })],
            ..Default::default()
        });
        if let Some(picture) = renderer.picture.as_ref().filter(|p| p.owner == self.owner()) {
            pass.set_pipeline(&renderer.soft_pipeline);
            pass.set_bind_group(0, &picture.bind, &[]);
            pass.draw(0..3, 0..1);
        }
        drop(pass);
        Vec::new()
    }

    fn paint(&self, _info: egui::PaintCallbackInfo, pass: &mut wgpu::RenderPass<'static>, resources: &CallbackResources) {
        let Some(renderer) = resources.get::<VideoRenderer>() else { return };
        if let Some(picture) = renderer.picture.as_ref().filter(|p| p.owner == self.owner()) {
            pass.set_pipeline(&renderer.pipeline);
            pass.set_bind_group(0, &picture.bind, &[]);
            pass.draw(0..3, 0..1);
        }
    }
}

/// Paint the video centred in `area`, keeping its shape. Returns where it went.
pub fn paint(painter: &egui::Painter, area: egui::Rect, sink: &Arc<FrameSink>, hint: VideoHint, aspect: f32) -> egui::Rect {
    let size = if area.width() / area.height() > aspect {
        egui::vec2(area.height() * aspect, area.height())
    } else {
        egui::vec2(area.width(), area.width() / aspect)
    };
    let rect = egui::Rect::from_center_size(area.center(), size);
    let shown = rect.height() * painter.pixels_per_point();
    sink.set_target_height(shown as u32);
    painter.add(egui_wgpu::Callback::new_paint_callback(rect, VideoPaint { sink: sink.clone(), hint, shown }));
    rect
}
