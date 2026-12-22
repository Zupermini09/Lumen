//! The light behind the sign-in page. See lamp.wgsl.

use eframe::{egui, wgpu};
use egui_wgpu::{CallbackResources, CallbackTrait, ScreenDescriptor};

pub struct LampRenderer {
    pipeline: wgpu::RenderPipeline,
    params: wgpu::Buffer,
    bind: wgpu::BindGroup,
}

impl LampRenderer {
    pub fn new(device: &wgpu::Device, target: wgpu::TextureFormat) -> Self {
        let shader =
            device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("lamp"), source: wgpu::ShaderSource::Wgsl(include_str!("lamp.wgsl").into()) });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("lamp"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                count: None,
            }],
        });
        let pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("lamp"), bind_group_layouts: &[Some(&layout)], ..Default::default() });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("lamp"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState { module: &shader, entry_point: Some("vertex"), compilation_options: Default::default(), buffers: &[] },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fragment"),
                compilation_options: Default::default(),
                targets: &[Some(target.into())],
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        let params = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("lamp"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("lamp"),
            layout: &layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: params.as_entire_binding() }],
        });
        Self { pipeline, params, bind }
    }
}

struct LampPaint([f32; 4]);

impl CallbackTrait for LampPaint {
    fn prepare(
        &self,
        _device: &wgpu::Device,
        queue: &wgpu::Queue,
        _screen: &ScreenDescriptor,
        _encoder: &mut wgpu::CommandEncoder,
        resources: &mut CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        if let Some(lamp) = resources.get::<LampRenderer>() {
            queue.write_buffer(&lamp.params, 0, bytemuck::bytes_of(&self.0));
        }
        Vec::new()
    }

    fn paint(&self, _info: egui::PaintCallbackInfo, pass: &mut wgpu::RenderPass<'static>, resources: &CallbackResources) {
        let Some(lamp) = resources.get::<LampRenderer>() else { return };
        pass.set_pipeline(&lamp.pipeline);
        pass.set_bind_group(0, &lamp.bind, &[]);
        pass.draw(0..3, 0..1);
    }
}

/// `level` goes from 0 (resting) to 1 (busy).
pub fn paint(ui: &egui::Ui, area: egui::Rect, level: f32) {
    // An hour is long enough; later the numbers get too large for the shader to be exact.
    let time = (ui.input(|i| i.time) % 3600.0) as f32;
    ui.painter().add(egui_wgpu::Callback::new_paint_callback(area, LampPaint([area.width(), area.height(), time, level])));
    if ui.input(|i| i.focused) || level > 0.0 {
        super::soon(ui, 33);
    }
}
