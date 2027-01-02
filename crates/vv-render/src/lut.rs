use std::sync::{Arc, Mutex, Weak};
use vv_core::lut::Cube;
use wgpu::util::DeviceExt;

#[derive(Default)]
pub(crate) struct LutCache(Mutex<Vec<(Weak<Cube>, wgpu::Buffer)>>);

impl LutCache {
    pub(crate) fn buffer(&self, device: &wgpu::Device, cube: &Arc<Cube>) -> wgpu::Buffer {
        let mut entries = self.0.lock().unwrap();
        entries.retain(|(key, _)| key.strong_count() > 0);
        let key = Arc::downgrade(cube);
        if let Some((_, buffer)) = entries.iter().find(|(k, _)| k.ptr_eq(&key)) {
            return buffer.clone();
        }
        let tables = cube.tables();
        let mut rows = vec![[0.0; 4]; 4];
        for (i, t) in tables.into_iter().enumerate() {
            if let Some(t) = t {
                rows[i * 2] = [t.min[0], t.min[1], t.min[2], t.size as f32];
                rows[i * 2 + 1] = [t.max[0], t.max[1], t.max[2], 0.0];
                rows.extend(t.rows.iter().map(|&[r, g, b]| [r, g, b, 0.0]));
            }
        }
        let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("cube tables"),
            contents: bytemuck::cast_slice(&rows),
            usage: wgpu::BufferUsages::STORAGE,
        });
        entries.push((key, buffer.clone()));
        buffer
    }
}

pub(crate) fn pipeline(device: &wgpu::Device, format: wgpu::TextureFormat) -> wgpu::RenderPipeline {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("cube"),
        source: wgpu::ShaderSource::Wgsl(include_str!("shaders/lut.wgsl").into()),
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("cube"),
        layout: None,
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs"),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: Default::default(),
        }),
        primitive: Default::default(),
        depth_stencil: None,
        multisample: Default::default(),
        multiview_mask: None,
        cache: None,
    })
}

pub(crate) fn bind(
    device: &wgpu::Device,
    pipeline: &wgpu::RenderPipeline,
    src: &wgpu::Texture,
    lut: &wgpu::Buffer,
    strength: f32,
    opacity: f32,
) -> wgpu::BindGroup {
    let amount = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("cube strength and opacity"),
        contents: bytemuck::bytes_of(&[strength.min(1.0), opacity]),
        usage: wgpu::BufferUsages::UNIFORM,
    });
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("cube"),
        layout: &pipeline.get_bind_group_layout(0),
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&src.create_view(&Default::default())),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: lut.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: amount.as_entire_binding(),
            },
        ],
    })
}
