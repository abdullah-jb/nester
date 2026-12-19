//! GPU canvas: one vertex buffer with every part type (fan-triangulated) and one instance buffer
//! with every placement; one instanced draw call per part type (PLAN §11.3).

use crate::scene::{SHEET, Scene, View};
use iced::mouse;
use iced::wgpu;
use iced::wgpu::util::DeviceExt;
use iced::widget::shader::{self, Viewport};
use iced::{Rectangle, Size};
use std::sync::Arc;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Vertex {
    pos: [f32; 2],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Instance {
    pos: [f32; 2],
    rot: [f32; 2],
    scale: [f32; 2],
    color: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Uniforms {
    a: [f32; 4], // centre x, centre y, zoom, unused
    b: [f32; 4], // width, height (logical px), unused, unused
}

/// Program for the `shader` widget. Mouse handling publishes messages so the view lives in the app.
pub struct GpuCanvas<'a, M> {
    pub scene: &'a Arc<Scene>,
    pub generation: u64,
    pub view: View,
    pub on_event: &'a dyn Fn(crate::CanvasEvent) -> M,
}

#[derive(Default)]
pub struct DragState {
    last: Option<iced::Point>,
}

impl<M> shader::Program<M> for GpuCanvas<'_, M> {
    type State = DragState;
    type Primitive = Primitive;

    fn update(
        &self,
        state: &mut DragState,
        event: &iced::Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<shader::Action<M>> {
        crate::canvas_input(state_last(state), event, bounds, cursor)
            .map(|e| shader::Action::publish((self.on_event)(e)).and_capture())
    }

    fn draw(&self, _state: &DragState, _cursor: mouse::Cursor, bounds: Rectangle) -> Primitive {
        Primitive {
            scene: Arc::clone(self.scene),
            generation: self.generation,
            view: self.view,
            size: bounds.size(),
        }
    }

    fn mouse_interaction(
        &self,
        state: &DragState,
        _bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> mouse::Interaction {
        if state.last.is_some() {
            mouse::Interaction::Grabbing
        } else {
            mouse::Interaction::Grab
        }
    }
}

fn state_last(s: &mut DragState) -> &mut Option<iced::Point> {
    &mut s.last
}

#[derive(Debug)]
pub struct Primitive {
    scene: Arc<Scene>,
    generation: u64,
    view: View,
    size: Size,
}

impl std::fmt::Debug for Scene {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Scene({} parts)", self.parts.len())
    }
}

pub struct Pipeline {
    pipeline: wgpu::RenderPipeline,
    uniforms: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    vertices: Option<wgpu::Buffer>,
    instances: Option<wgpu::Buffer>,
    /// (vertex range, instance range) per draw call.
    draws: Vec<(std::ops::Range<u32>, std::ops::Range<u32>)>,
    generation: u64,
}

impl shader::Pipeline for Pipeline {
    fn new(device: &wgpu::Device, _queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("nest.canvas.uniforms"),
            size: std::mem::size_of::<Uniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("nest.canvas.bgl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("nest.canvas.bg"),
            layout: &layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniforms.as_entire_binding(),
            }],
        });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("nest.canvas.layout"),
            bind_group_layouts: &[&layout],
            push_constant_ranges: &[],
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("nest.canvas.shader"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(SHADER)),
        });
        let vertex_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Vertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &wgpu::vertex_attr_array![0 => Float32x2],
        };
        let instance_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Instance>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &wgpu::vertex_attr_array![1 => Float32x2, 2 => Float32x2, 3 => Float32x2, 4 => Float32x4],
        };
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("nest.canvas.pipeline"),
            layout: Some(&pl),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_main"),
                buffers: &[vertex_layout, instance_layout],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            multiview: None,
            cache: None,
        });
        Pipeline {
            pipeline,
            uniforms,
            bind_group,
            vertices: None,
            instances: None,
            draws: Vec::new(),
            generation: u64::MAX,
        }
    }
}

impl Pipeline {
    fn upload(&mut self, device: &wgpu::Device, scene: &Scene) {
        let mut verts: Vec<Vertex> = Vec::new();
        let mut type_ranges = Vec::new();
        for t in &scene.types {
            let start = verts.len() as u32;
            let n = t.outline.len();
            for i in 0..n {
                verts.push(Vertex { pos: [0.0, 0.0] });
                verts.push(Vertex { pos: t.outline[i] });
                verts.push(Vertex {
                    pos: t.outline[(i + 1) % n],
                });
            }
            type_ranges.push(start..verts.len() as u32);
        }
        let sq_start = verts.len() as u32;
        for p in [
            [0.0, 0.0],
            [1.0, 0.0],
            [1.0, 1.0],
            [0.0, 0.0],
            [1.0, 1.0],
            [0.0, 1.0],
        ] {
            verts.push(Vertex { pos: p });
        }
        let square = sq_start..verts.len() as u32;

        let mut inst: Vec<Instance> = Vec::with_capacity(scene.sheets.len() + scene.parts.len());
        let mut draws = Vec::new();
        for s in &scene.sheets {
            inst.push(Instance {
                pos: s.pos,
                rot: [1.0, 0.0],
                scale: s.scale,
                color: [0.86, 0.87, 0.89, 1.0],
            });
        }
        draws.push((square, 0..inst.len() as u32));
        let mut i = 0;
        while i < scene.parts.len() {
            let kind = scene.parts[i].kind;
            let start = inst.len() as u32;
            while i < scene.parts.len() && scene.parts[i].kind == kind {
                let p = scene.parts[i];
                let c = scene
                    .types
                    .get(kind as usize)
                    .map(|t| t.color)
                    .unwrap_or([0.5, 0.5, 0.5, 1.0]);
                inst.push(Instance {
                    pos: p.pos,
                    rot: [p.angle.cos(), p.angle.sin()],
                    scale: p.scale,
                    color: c,
                });
                i += 1;
            }
            if let Some(r) = type_ranges.get(kind as usize).filter(|_| kind != SHEET) {
                draws.push((r.clone(), start..inst.len() as u32));
            }
        }
        self.vertices = Some(
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("nest.canvas.vertices"),
                contents: bytemuck::cast_slice(&verts),
                usage: wgpu::BufferUsages::VERTEX,
            }),
        );
        self.instances = Some(
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("nest.canvas.instances"),
                contents: bytemuck::cast_slice(&inst),
                usage: wgpu::BufferUsages::VERTEX,
            }),
        );
        self.draws = draws;
    }
}

impl shader::Primitive for Primitive {
    type Pipeline = Pipeline;

    fn prepare(
        &self,
        pipeline: &mut Pipeline,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        _bounds: &Rectangle,
        _viewport: &Viewport,
    ) {
        if pipeline.generation != self.generation {
            pipeline.upload(device, &self.scene);
            pipeline.generation = self.generation;
        }
        let u = Uniforms {
            a: [
                self.view.center[0],
                self.view.center[1],
                self.view.zoom,
                0.0,
            ],
            b: [
                self.size.width.max(1.0),
                self.size.height.max(1.0),
                0.0,
                0.0,
            ],
        };
        queue.write_buffer(&pipeline.uniforms, 0, bytemuck::bytes_of(&u));
    }

    fn render(
        &self,
        pipeline: &Pipeline,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        clip: &Rectangle<u32>,
    ) {
        let (Some(v), Some(i)) = (&pipeline.vertices, &pipeline.instances) else {
            return;
        };
        if clip.width == 0 || clip.height == 0 {
            return;
        }
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("nest.canvas.pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        pass.set_viewport(
            clip.x as f32,
            clip.y as f32,
            clip.width as f32,
            clip.height as f32,
            0.0,
            1.0,
        );
        pass.set_pipeline(&pipeline.pipeline);
        pass.set_bind_group(0, &pipeline.bind_group, &[]);
        pass.set_vertex_buffer(0, v.slice(..));
        pass.set_vertex_buffer(1, i.slice(..));
        for (vr, ir) in &pipeline.draws {
            pass.draw(vr.clone(), ir.clone());
        }
    }
}

const SHADER: &str = r#"
struct Uniforms { a: vec4<f32>, b: vec4<f32> };
@group(0) @binding(0) var<uniform> u: Uniforms;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) color: vec4<f32>,
};

@vertex
fn vs_main(
    @location(0) local: vec2<f32>,
    @location(1) ipos: vec2<f32>,
    @location(2) irot: vec2<f32>,
    @location(3) iscale: vec2<f32>,
    @location(4) icolor: vec4<f32>,
) -> VsOut {
    let s = local * iscale;
    let r = vec2<f32>(irot.x * s.x - irot.y * s.y, irot.y * s.x + irot.x * s.y);
    let world = r + ipos;
    let screen = (world - u.a.xy) * u.a.z;
    var out: VsOut;
    out.pos = vec4<f32>(screen.x / (u.b.x * 0.5), screen.y / (u.b.y * 0.5), 0.0, 1.0);
    out.color = icolor;
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    return in.color;
}
"#;
