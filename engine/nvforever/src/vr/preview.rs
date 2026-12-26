//! The desktop window in VR (vr/mod.rs): a preview of the left eye, cropped to the window's
//! 16:9 and scaled down, with the interface panel over it [design, the fork owner 2026-12-21: "i can
//! see both eyes, when i should see only one eye. make it non-resizable 720p window"].
//! Before it, no camera drew to the window in VR, so the desktop showed whatever was last
//! there.
//!
//! The picture is not drawn again: a camera of its own on the window (so Bevy acquires and
//! presents the window's image each frame) draws nothing of the world (an unused render
//! layer, [`PREVIEW_LAYER`]), and after its own passes the eye's finished image is sampled
//! into the window's image ([`preview_blit`], `preview.wgsl`), then the panel's image over it
//! (premultiplied alpha, as the runtime composites it: render.rs `end_frame`). Both are the
//! runtime's swapchain images, which go back to it as colour attachments, so each sampled image
//! is touched by an empty colour pass afterwards to return it to that layout [documented:
//! OpenXR 1.0 XR_KHR_vulkan_enable, "the application must not transition the image to a
//! layout other than COLOR_ATTACHMENT_OPTIMAL" before releasing it; hypothesis: wgpu puts a
//! sampled image in a shader-read layout until its next use].

use bevy::camera::visibility::RenderLayers;
use bevy::camera::{ManualTextureViewHandle, RenderTarget};
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::prelude::*;
use bevy::render::extract_component::ExtractComponent;
use bevy::render::texture::ManualTextureViews;
use bevy::render::view::ViewTarget;
use bevy::render::RenderApp;
use bevy::window::WindowRef;

use super::render::XrFrameInfo;

/// The desktop window's size in VR (physical pixels), fixed: 720p.
pub const WINDOW_SIZE: UVec2 = UVec2::new(crate::window_mode::FIXED_SIZE.0, crate::window_mode::FIXED_SIZE.1);

/// A render layer nothing else uses: the preview camera draws no world, sprite or mesh.
pub const PREVIEW_LAYER: usize = 62;

/// Marks the camera that draws the preview into the window.
#[derive(Component, Clone, Copy, Default, ExtractComponent)]
#[extract_app(RenderApp)]
pub struct VrPreview;

/// The preview's camera: last in the frame, after the eyes and the panel.
pub fn spawn(world: &mut World) {
    world.spawn((
        Name::new("VR desktop preview"),
        VrPreview,
        Camera2d,
        Camera { order: 500, clear_color: ClearColorConfig::Custom(Color::BLACK), ..default() },
        RenderTarget::Window(WindowRef::Primary),
        RenderLayers::layer(PREVIEW_LAYER),
        Tonemapping::None,
        Msaa::Off,
    ));
    info!("VR: the window shows the left eye ({}x{}, not resizable) with the interface over it", WINDOW_SIZE.x, WINDOW_SIZE.y);
}

/// The blit's layout and pipelines (one per window format: the eye's, opaque, and the
/// panel's, blended).
#[derive(Default)]
pub struct PreviewBlit {
    layout: Option<wgpu::BindGroupLayout>,
    sampler: Option<wgpu::Sampler>,
    pipelines: Vec<(wgpu::TextureFormat, wgpu::RenderPipeline, wgpu::RenderPipeline)>,
}

fn pipeline(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, format: wgpu::TextureFormat, entry: &str, blend: Option<wgpu::BlendState>) -> wgpu::RenderPipeline {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("vr_preview"), source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(include_str!("preview.wgsl"))) });
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("vr_preview"), bind_group_layouts: &[Some(layout)], immediate_size: 0 });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("vr_preview"),
        layout: Some(&pipeline_layout),
        vertex: wgpu::VertexState { module: &shader, entry_point: Some("vertex"), compilation_options: default(), buffers: &[] },
        fragment: Some(wgpu::FragmentState { module: &shader, entry_point: Some(entry), compilation_options: default(), targets: &[Some(wgpu::ColorTargetState { format, blend, write_mask: wgpu::ColorWrites::ALL })] }),
        primitive: default(),
        depth_stencil: None,
        multisample: default(),
        multiview_mask: None,
        cache: None,
    })
}

/// The eye's image and the panel's into the window's (see the module doc).
pub fn preview_blit(
    view: bevy::render::renderer::ViewQuery<(&ViewTarget, &VrPreview)>,
    info: Option<Res<XrFrameInfo>>,
    manual: Res<ManualTextureViews>,
    device: Res<bevy::render::renderer::RenderDevice>,
    mut blit: Local<PreviewBlit>,
    mut ctx: bevy::render::renderer::RenderContext,
) {
    let (target, _) = view.into_inner();
    let Some(info) = info else { return };
    if !info.active {
        return;
    }
    let (Some(out), Some(format)) = (target.out_texture(), target.out_texture_view_format()) else { return };
    let eye = (info.should_render && !info.world_hidden).then(|| manual.get(&ManualTextureViewHandle(info.handles[0]))).flatten();
    let panel = manual.get(&ManualTextureViewHandle(super::stereo::PANEL_HANDLE));
    let device = device.wgpu_device();
    let layout = blit
        .layout
        .get_or_insert_with(|| {
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("vr_preview_layout"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None },
                ],
            })
        })
        .clone();
    let sampler = blit
        .sampler
        .get_or_insert_with(|| {
            device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("vr_preview_sampler"),
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                address_mode_u: wgpu::AddressMode::ClampToEdge,
                address_mode_v: wgpu::AddressMode::ClampToEdge,
                ..default()
            })
        })
        .clone();
    if !blit.pipelines.iter().any(|(f, ..)| *f == format) {
        // The panel's image holds premultiplied colour (its cameras draw over a clear of
        // transparent black), composited as the runtime does it.
        let over = wgpu::BlendState {
            color: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha, operation: wgpu::BlendOperation::Add },
            alpha: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha, operation: wgpu::BlendOperation::Add },
        };
        let eye_pipeline = pipeline(device, &layout, format, "eye", None);
        let panel_pipeline = pipeline(device, &layout, format, "panel", Some(over));
        blit.pipelines.push((format, eye_pipeline, panel_pipeline));
    }
    let Some((_, eye_pipeline, panel_pipeline)) = blit.pipelines.iter().find(|(f, ..)| *f == format) else { return };
    let group = |view: &bevy::render::render_resource::TextureView| {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("vr_preview_group"),
            layout: &layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(view) }, wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&sampler) }],
        })
    };
    let eye_group = eye.map(|e| group(&e.texture_view));
    let panel_group = panel.map(|p| group(&p.texture_view));
    let encoder = ctx.command_encoder();
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("vr_preview"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: out,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        if let Some(g) = &eye_group {
            pass.set_pipeline(eye_pipeline);
            pass.set_bind_group(0, g, &[]);
            pass.draw(0..3, 0..1);
        }
        if let Some(g) = &panel_group {
            pass.set_pipeline(panel_pipeline);
            pass.set_bind_group(0, g, &[]);
            pass.draw(0..3, 0..1);
        }
    }
    // The runtime's images back to colour attachments before they are released (module doc).
    for sampled in [eye, panel].into_iter().flatten() {
        let _ = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("vr_preview_restore"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &sampled.texture_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
    }
}

/// Where the preview samples the eye: the window's 16:9 cut from the middle of the square
/// eye image, as UV (left, top, width, height). Mirrors `preview.wgsl` `eye_uv`.
#[cfg_attr(not(test), allow(dead_code))]
pub fn eye_crop(eye: UVec2, window: UVec2) -> [f32; 4] {
    let eye_aspect = eye.x as f32 / eye.y.max(1) as f32;
    let window_aspect = window.x as f32 / window.y.max(1) as f32;
    if window_aspect >= eye_aspect {
        let h = eye_aspect / window_aspect;
        [0.0, 0.5 - h / 2.0, 1.0, h]
    } else {
        let w = window_aspect / eye_aspect;
        [0.5 - w / 2.0, 0.0, w, 1.0]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_shows_the_middle_of_the_square_eye_at_16_by_9() {
        let [l, t, w, h] = eye_crop(UVec2::splat(3024), WINDOW_SIZE);
        assert_eq!((l, w), (0.0, 1.0), "the eye's full width");
        assert!((h - 0.5625).abs() < 1e-6, "9/16 of its height: {h}");
        assert!((t - 0.21875).abs() < 1e-6, "centred: {t}");
        let [l, _, w, h] = eye_crop(UVec2::new(2000, 1000), WINDOW_SIZE);
        assert_eq!(h, 1.0);
        assert!((w - (16.0 / 9.0) / 2.0).abs() < 1e-6 && (l - (1.0 - w) / 2.0).abs() < 1e-6, "a wider eye: its middle, full height");
    }
}
