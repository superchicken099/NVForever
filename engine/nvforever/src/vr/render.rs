//! The render world's part of the VR frame (vr/mod.rs): before Bevy prepares the views, the
//! frame is begun and each eye's swapchain image acquired and put behind that eye camera's
//! manual texture view; after the frame's GPU work was submitted, the images go back to the
//! runtime and the frame ends with one projection layer drawn from the same eye poses the
//! cameras were placed with, and the interface panel over it as a quad layer of its own
//! (stereo.rs `InterfacePanel`).
//!
//! [design] Pipelined rendering: the main world waits for frame N+1 (`xrWaitFrame`) while the
//! render world draws frame N; `xrWaitFrame` blocks until frame N was begun [documented:
//! OpenXR 1.0 §10.4 "xrWaitFrame"], so the two stay in step.

use bevy::camera::ManualTextureViewHandle;
use bevy::prelude::*;
use bevy::render::RenderApp;
use bevy::render::extract_resource::ExtractResource;
use bevy::render::texture::{ManualTextureView, ManualTextureViews};
use openxr as xr;

use super::xr::{EyeView, XrShared};

/// What the main world decided for the frame it hands to the render world.
#[derive(Resource, Clone, Default, ExtractResource)]
#[extract_app(RenderApp)]
pub struct XrFrameInfo {
    /// The frame was waited and the session runs: begin and end it.
    pub active: bool,
    pub should_render: bool,
    pub display_time: i64,
    pub views: [EyeView; 2],
    pub handles: [u32; 2],
    pub serial: u64,
    /// The interface panel this frame: its pose (stage space, metres) and size (metres); none
    /// before the head is tracked (stereo.rs `place_panel`).
    pub panel: Option<(xr::Posef, Vec2)>,
    /// The quads that show the panel's image this frame (all of it, or parts of it: the HUD
    /// on the hand, hand_hud.rs), drawn in this order over the world.
    pub quads: Vec<PanelQuad>,
    /// The lasers' picture this frame, for the quads that show it (laser.rs).
    pub lasers: super::laser::Sheet,
    /// Behind a loading screen: the eyes' world is left out of the frame, the runtime shows
    /// the panel alone on black (stereo.rs `place_panel`; Reborn's "the main menu and the
    /// loading screens have no 3D scene", vr_stereo_renderer.h). Neither the place being
    /// left nor the one being loaded is seen, and a frame the loading holds back cannot
    /// carry a picture of the world along with the head: the runtime keeps the panel, a
    /// layer of the room, where it stands.
    pub world_hidden: bool,
    /// Test aid (test_head.rs): what the quads' places are moved by for the runtime.
    pub looked: Option<Transform>,
}

/// A quad layer showing the panel image or a part of it.
#[derive(Clone, Copy, Debug)]
pub struct PanelQuad {
    /// Pose (stage space) and size (metres).
    pub pose: xr::Posef,
    pub size: Vec2,
    /// The part of the image (pixels: left, top, width, height); none for all of it.
    pub crop: Option<[i32; 4]>,
    /// A part of the lasers' picture instead of the panel's image.
    pub laser: bool,
}

/// Which of `quads` fit in `room` layers: over it, the smallest parts of the panel's image are
/// left out first, the last quad (the reticle, stereo.rs) never.
fn fitting(quads: &[PanelQuad], room: usize) -> Vec<PanelQuad> {
    let mut kept = quads.to_vec();
    while kept.len() > room.max(1) {
        let area = |q: &PanelQuad| q.crop.filter(|_| !q.laser).map_or(i64::MAX, |c| i64::from(c[2]) * i64::from(c[3]));
        let least = (0..kept.len() - 1).min_by_key(|&i| area(&kept[i])).unwrap_or(0);
        kept.remove(least);
    }
    kept
}

pub fn begin_frame(info: Option<Res<XrFrameInfo>>, shared: Option<Res<XrShared>>, mut manual: ResMut<ManualTextureViews>, (device, queue): (Res<bevy::render::renderer::RenderDevice>, Res<bevy::render::renderer::RenderQueue>)) {
    let (Some(info), Some(shared)) = (info, shared) else { return };
    if !info.active {
        return;
    }
    let mut guard = shared.0.lock().unwrap();
    let Some(parts) = guard.as_mut() else { return };
    if parts.begun {
        // The previous frame never ended (should not happen): end it empty.
        let blend = parts.blend;
        let _ = parts.stream.end(xr::Time::from_nanos(info.display_time), blend, &[]);
        parts.begun = false;
    }
    let t0 = std::time::Instant::now();
    if let Err(e) = parts.stream.begin() {
        warn!("VR: xrBeginFrame: {e}");
        return;
    }
    parts.begun = true;
    if !info.should_render {
        return;
    }
    for eye in 0..2 {
        let sc = &mut parts.eyes[eye];
        let index = match sc.handle.acquire_image() {
            Ok(i) => i as usize,
            Err(e) => {
                warn!("VR: acquire eye {eye}: {e}");
                continue;
            }
        };
        if let Err(e) = sc.handle.wait_image(xr::Duration::INFINITE) {
            warn!("VR: wait eye {eye}: {e}");
        }
        sc.acquired = Some(index);
        manual.insert(
            ManualTextureViewHandle(info.handles[eye]),
            ManualTextureView { texture_view: sc.views[index].clone(), size: sc.size, view_format: wgpu_format(&sc.views[index]) },
        );
    }
    // The interface panel's image, which its cameras draw into (stereo.rs `PANEL_HANDLE`).
    let sc = &mut parts.panel;
    match sc.handle.acquire_image() {
        Ok(i) => {
            let index = i as usize;
            if let Err(e) = sc.handle.wait_image(xr::Duration::INFINITE) {
                warn!("VR: wait panel: {e}");
            }
            sc.acquired = Some(index);
            manual.insert(
                ManualTextureViewHandle(super::stereo::PANEL_HANDLE),
                ManualTextureView { texture_view: sc.views[index].clone(), size: sc.size, view_format: wgpu_format(&sc.views[index]) },
            );
        }
        Err(e) => warn!("VR: acquire panel: {e}"),
    }
    // The lasers' picture, when a quad shows it this frame.
    if info.quads.iter().any(|q| q.laser) {
        let sc = &mut parts.laser;
        match sc.handle.acquire_image() {
            Ok(i) => {
                let index = i as usize;
                if let Err(e) = sc.handle.wait_image(xr::Duration::INFINITE) {
                    warn!("VR: wait laser: {e}");
                }
                sc.acquired = Some(index);
                let pixels = info.lasers.paint();
                let texture = sc.views[index].texture();
                queue.write_texture(
                    texture.as_image_copy(),
                    &pixels,
                    wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(sc.size.x * 4), rows_per_image: None },
                    wgpu::Extent3d { width: sc.size.x, height: sc.size.y, depth_or_array_layers: 1 },
                );
                // The runtime takes its images back as colour targets [documented: OpenXR 1.0
                // XR_KHR_vulkan_enable2, "VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL"]; the copy
                // leaves it a copy's target.
                let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("vr_lasers") });
                encoder.transition_resources(std::iter::empty(), std::iter::once(wgpu::wgt::TextureTransition { texture, selector: None, state: wgpu::wgt::TextureUses::COLOR_TARGET }));
                queue.submit([encoder.finish()]);
            }
            Err(e) => warn!("VR: acquire laser: {e}"),
        }
    }
    parts.wait_ms.0 += t0.elapsed().as_secs_f64() * 1000.0;
}

fn wgpu_format(_view: &bevy::render::render_resource::TextureView) -> bevy::render::render_resource::TextureFormat {
    super::EYE_FORMAT.get().copied().unwrap_or(bevy::render::render_resource::TextureFormat::Rgba8UnormSrgb)
}

pub fn end_frame(info: Option<Res<XrFrameInfo>>, shared: Option<Res<XrShared>>) {
    let (Some(info), Some(shared)) = (info, shared) else { return };
    if !info.active {
        return;
    }
    let mut guard = shared.0.lock().unwrap();
    let Some(parts) = guard.as_mut() else { return };
    if !parts.begun {
        return;
    }
    let mut ready = info.should_render;
    if parts.frames_ended == 30 || parts.frames_ended.is_multiple_of(900) {
        info!("VR: end frame {}: should_render {}, acquired {:?} {:?}", parts.frames_ended, info.should_render, parts.eyes[0].acquired, parts.eyes[1].acquired);
    }
    for (eye, sc) in parts.eyes.iter_mut().enumerate() {
        if sc.acquired.take().is_some() {
            if let Err(e) = sc.handle.release_image() {
                warn!("VR: release eye {eye}: {e}");
                ready = false;
            }
        } else {
            ready = false;
        }
    }
    let mut panel_ready = false;
    if parts.panel.acquired.take().is_some() {
        match parts.panel.handle.release_image() {
            Ok(()) => panel_ready = true,
            Err(e) => warn!("VR: release panel: {e}"),
        }
    }
    let mut laser_ready = false;
    if parts.laser.acquired.take().is_some() {
        match parts.laser.handle.release_image() {
            Ok(()) => laser_ready = true,
            Err(e) => warn!("VR: release laser: {e}"),
        }
    }
    let time = xr::Time::from_nanos(info.display_time);
    let blend = parts.blend;
    let t_end = std::time::Instant::now();
    let result = if ready {
        let rect = |s: UVec2| xr::Rect2Di { offset: xr::Offset2Di { x: 0, y: 0 }, extent: xr::Extent2Di { width: s.x as i32, height: s.y as i32 } };
        let v = &info.views;
        let views = [
            xr::CompositionLayerProjectionView::new()
                .pose(v[0].pose)
                .fov(v[0].fov)
                .sub_image(xr::SwapchainSubImage::new().swapchain(&parts.eyes[0].handle).image_array_index(0).image_rect(rect(parts.eyes[0].size))),
            xr::CompositionLayerProjectionView::new()
                .pose(v[1].pose)
                .fov(v[1].fov)
                .sub_image(xr::SwapchainSubImage::new().swapchain(&parts.eyes[1].handle).image_array_index(0).image_rect(rect(parts.eyes[1].size))),
        ];
        let layer = xr::CompositionLayerProjection::new().space(&parts.stage).views(&views);
        // The interface over the world: drawn at the panel image's own resolution and placed by
        // the runtime, not through the eyes' upscaler. Drawn into the eyes (a textured quad),
        // it went through DLSS at a third of the eye's size: soft, with trails behind it
        // [observed: rig 2026-12-15, DLSS Ultra Performance]. The interface's blending over a
        // clear image leaves its colours premultiplied by alpha, as the layer expects
        // [documented: OpenXR 1.0 §10.6.1, XR_COMPOSITION_LAYER_BLEND_TEXTURE_SOURCE_ALPHA_BIT].
        if panel_ready && !info.quads.is_empty() {
            let full = rect(parts.panel.size);
            let room = parts.max_layers.saturating_sub(1);
            if info.quads.len() > room {
                static TOLD: std::sync::Once = std::sync::Once::new();
                TOLD.call_once(|| warn!("VR: {} parts of the interface to show, the runtime takes {room} besides the world: the smallest are left out", info.quads.len()));
            }
            let fit = fitting(&info.quads, room);
            let quads: Vec<_> = fit
                .iter()
                .filter(|q| !q.laser || laser_ready)
                .map(|q| {
                    let r = q.crop.map_or(full, |c| xr::Rect2Di { offset: xr::Offset2Di { x: c[0], y: c[1] }, extent: xr::Extent2Di { width: c[2], height: c[3] } });
                    let swapchain = if q.laser { &parts.laser.handle } else { &parts.panel.handle };
                    xr::CompositionLayerQuad::new()
                        .layer_flags(xr::CompositionLayerFlags::BLEND_TEXTURE_SOURCE_ALPHA)
                        .space(&parts.stage)
                        .eye_visibility(xr::EyeVisibility::BOTH)
                        .sub_image(xr::SwapchainSubImage::new().swapchain(swapchain).image_array_index(0).image_rect(r))
                        .pose(info.looked.map_or(q.pose, |l| super::hand_hud::posef(&(l * super::xr::pose_to_transform(&q.pose, 1.0)))))
                        .size(xr::Extent2Df { width: q.size.x, height: q.size.y })
                })
                .collect();
            let mut layers: Vec<&xr::CompositionLayerBase<'_, xr::Vulkan>> = if info.world_hidden { Vec::new() } else { vec![&layer] };
            layers.extend(quads.iter().map(|q| &**q));
            parts.stream.end(time, blend, &layers)
        } else if info.world_hidden {
            parts.stream.end(time, blend, &[])
        } else {
            parts.stream.end(time, blend, &[&layer])
        }
    } else {
        parts.stream.end(time, blend, &[])
    };
    parts.begun = false;
    parts.wait_ms.1 += t_end.elapsed().as_secs_f64() * 1000.0;
    parts.wait_ms.2 += 1;
    if parts.wait_ms.2 >= 600 {
        let w = parts.wait_ms;
        info!("VR: render thread: begin + acquire + wait images {:.2} ms, release + xrEndFrame {:.2} ms (mean of {})", w.0 / w.2 as f64, w.1 / w.2 as f64, w.2);
        parts.wait_ms = (0.0, 0.0, 0);
    }
    match result {
        Ok(()) => {
            parts.frames_ended += 1;
            if parts.frames_ended == 1 || parts.frames_ended.is_multiple_of(5400) {
                info!("VR: {} frames handed to the runtime", parts.frames_ended);
            }
        }
        Err(e) => warn!("VR: xrEndFrame: {e}"),
    }
}

/// The blit of [`late_blit`]: its layout and a pipeline per swapchain format.
#[derive(Default)]
pub struct LateBlit {
    layout: Option<wgpu::BindGroupLayout>,
    pipelines: Vec<(bevy::render::render_resource::TextureFormat, wgpu::RenderPipeline)>,
}

/// A late-upscaled eye (upscaler/prep.rs `LateUpscale`): its upscaler's output, once the
/// upscaler has run after the post passes, into the eye's swapchain image (`late_blit.wgsl`).
pub fn late_blit(
    view: bevy::render::renderer::ViewQuery<(&crate::upscaler::prep::PreparedUpscale, &crate::upscaler::prep::LateUpscale)>,
    manual: Res<ManualTextureViews>,
    device: Res<bevy::render::renderer::RenderDevice>,
    mut blit: Local<LateBlit>,
    mut ctx: bevy::render::renderer::RenderContext,
) {
    let (prepared, late) = view.into_inner();
    let Some(output) = &prepared.late else { return };
    // (A foveated eye's parts are joined instead: fovea.rs.)
    let Some(target) = late.swapchain.and_then(|s| manual.get(&ManualTextureViewHandle(s))) else { return };
    let device = device.wgpu_device();
    let layout = blit.layout.get_or_insert_with(|| {
        device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("vr_late_blit_layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: false }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
                count: None,
            }],
        })
    }).clone();
    let format = target.view_format;
    if !blit.pipelines.iter().any(|(f, _)| *f == format) {
        let pipeline = crate::upscaler::prep::fullscreen_pipeline(device, "vr_late_blit", include_str!("late_blit.wgsl"), &layout, "fragment", &[(format, wgpu::ColorWrites::ALL)]);
        blit.pipelines.push((format, pipeline));
    }
    let Some((_, pipeline)) = blit.pipelines.iter().find(|(f, _)| *f == format) else { return };
    let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("vr_late_blit_group"),
        layout: &layout,
        entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&output.view) }],
    });
    let diagnostics = ctx.diagnostic_recorder();
    let diagnostics = diagnostics.as_deref();
    use bevy::render::diagnostic::RecordDiagnostics;
    let encoder = ctx.command_encoder();
    let span = diagnostics.time_span(encoder, "vr_late_blit");
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("vr_late_blit"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &target.texture_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.draw(0..3, 0..1);
    }
    span.end(encoder);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn over_the_runtimes_layers_the_smallest_parts_go_but_not_the_reticle() {
        let quad = |w: i32| PanelQuad { pose: xr::Posef::IDENTITY, size: Vec2::ONE, crop: Some([0, 0, w, 10]), laser: false };
        let quads: Vec<_> = [500, 20, 300, 40, 5].map(quad).to_vec();
        let widths = |q: Vec<PanelQuad>| q.iter().map(|q| q.crop.unwrap()[2]).collect::<Vec<_>>();
        assert_eq!(widths(fitting(&quads, 15)), [500, 20, 300, 40, 5]);
        assert_eq!(widths(fitting(&quads, 3)), [500, 300, 5]);
        // The lasers stay, however small their parts are.
        let mut quads = quads;
        quads[1].laser = true;
        assert_eq!(widths(fitting(&quads, 3)), [500, 20, 5]);
    }
}
