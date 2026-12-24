//! OpenXR plumbing for the VR mode (vr/mod.rs): the runtime, the instance and system made
//! before the renderer, the Vulkan extensions the runtime asks for (added to Bevy's own
//! device through `RawVulkanInitSettings`), and the session with its two eye swapchains
//! made once the renderer's device exists.
//!
//! - [design] No OpenXR loader: the active runtime's manifest (the `XR_RUNTIME_JSON`
//!   variable, else the registry's `ActiveRuntime`, as the Khronos loader reads them
//!   [documented: OpenXR loader specification, "Runtime Discovery"]) names its library, and
//!   `xrNegotiateLoaderRuntimeInterface` hands over its `xrGetInstanceProcAddr`
//!   [documented: same specification, "Loader/Runtime Interface Negotiation"]. Nothing is
//!   downloaded or shipped for it.
//! - [design] `XR_KHR_vulkan_enable` (the first version): the runtime lists the instance and
//!   device extensions it needs; Bevy keeps making the Vulkan instance and device itself, so the
//!   renderer's own setup is unchanged. `XR_KHR_vulkan_enable2` would make the runtime create
//!   them.

use std::ffi::{CStr, CString};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use ash::vk::Handle as _;
use bevy::prelude::*;
use openxr as xr;

pub const VIEW_TYPE: xr::ViewConfigurationType = xr::ViewConfigurationType::PRIMARY_STEREO;

/// What exists before the renderer: the runtime's instance and the headset.
#[derive(Resource, Clone)]
pub struct XrBoot {
    pub instance: xr::Instance,
    pub system: xr::SystemId,
    pub blend: xr::EnvironmentBlendMode,
    /// Recommended eye image size (pixels), the runtime's (SteamVR's render resolution).
    pub eye_size: UVec2,
}

/// The session's swapchain of one eye: the runtime's images as wgpu texture views.
pub struct EyeSwapchain {
    pub handle: xr::Swapchain<xr::Vulkan>,
    pub views: Vec<bevy::render::render_resource::TextureView>,
    pub size: UVec2,
    /// Image index acquired for the frame being drawn, if any.
    pub acquired: Option<usize>,
}

/// The running session's parts the render world uses (frame begin/end, swapchains).
pub struct XrRenderParts {
    pub stream: xr::FrameStream<xr::Vulkan>,
    pub eyes: [EyeSwapchain; 2],
    /// The interface panel's image (stereo.rs `InterfacePanel`), handed to the runtime as a
    /// quad layer of its own (render.rs `end_frame`).
    pub panel: EyeSwapchain,
    /// A few pixels of the interface's colour: the laser's quads (stereo.rs).
    pub laser: EyeSwapchain,
    pub stage: xr::Space,
    pub blend: xr::EnvironmentBlendMode,
    /// The most layers the runtime takes a frame (at least 16) [documented: OpenXR 1.0 §4.2,
    /// XrSystemGraphicsProperties::maxLayerCount]: more, and it refuses the whole frame.
    pub max_layers: usize,
    /// A frame was begun and not ended yet.
    pub begun: bool,
    pub frames_ended: u64,
    pub wait_ms: (f64, f64, u32),
}

// SAFETY: the OpenXR handles are only used behind the mutex, one thread at a time; the runtime
// allows calls from any thread when they are externally synchronized [documented: OpenXR 1.0
// §2.3 "Threading Behavior"].
unsafe impl Send for XrRenderParts {}

/// None while a lost session is being made again (vr/mod.rs `recover`).
#[derive(Resource, Clone)]
pub struct XrShared(pub Arc<Mutex<Option<XrRenderParts>>>);

/// Reads the active runtime's manifest path.
fn runtime_manifest() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("XR_RUNTIME_JSON") {
        if !p.trim().is_empty() {
            return Some(PathBuf::from(p));
        }
    }
    registry_active_runtime()
}

#[cfg(windows)]
fn registry_active_runtime() -> Option<PathBuf> {
    use windows_sys::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
    let key: Vec<u16> = "SOFTWARE\\Khronos\\OpenXR\\1\0".encode_utf16().collect();
    let value: Vec<u16> = "ActiveRuntime\0".encode_utf16().collect();
    let mut buf = vec![0u16; 1024];
    let mut size = (buf.len() * 2) as u32;
    // SAFETY: valid NUL-terminated wide strings and a buffer of `size` bytes.
    let r = unsafe {
        RegGetValueW(HKEY_LOCAL_MACHINE, key.as_ptr(), value.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), buf.as_mut_ptr().cast(), &mut size)
    };
    if r != 0 {
        return None;
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Some(PathBuf::from(String::from_utf16_lossy(&buf[..len])))
}

#[cfg(not(windows))]
fn registry_active_runtime() -> Option<PathBuf> {
    None
}

/// Loads the runtime's library and negotiates its `xrGetInstanceProcAddr`.
#[cfg(windows)]
fn runtime_entry() -> Result<(xr::Entry, String), String> {
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    let manifest = runtime_manifest().ok_or("no active OpenXR runtime (registry ActiveRuntime, XR_RUNTIME_JSON)")?;
    let text = std::fs::read_to_string(&manifest).map_err(|e| format!("{}: {e}", manifest.display()))?;
    let json: serde_json::Value = serde_json::from_str(&text).map_err(|e| format!("{}: {e}", manifest.display()))?;
    let lib = json["runtime"]["library_path"].as_str().ok_or("runtime manifest without runtime.library_path")?;
    let name = json["runtime"]["name"].as_str().unwrap_or("").to_string();
    let lib_path = {
        let p = Path::new(lib);
        if p.is_absolute() { p.to_path_buf() } else { manifest.parent().unwrap_or(Path::new(".")).join(p) }
    };
    let wide: Vec<u16> = lib_path.as_os_str().to_string_lossy().encode_utf16().chain(Some(0)).collect();
    // SAFETY: a NUL-terminated wide path; the library stays loaded for the process.
    let module = unsafe { LoadLibraryW(wide.as_ptr()) };
    if module.is_null() {
        return Err(format!("could not load {}", lib_path.display()));
    }
    // SAFETY: a NUL-terminated name.
    let proc = unsafe { GetProcAddress(module, c"xrNegotiateLoaderRuntimeInterface".as_ptr().cast()) }
        .ok_or("the runtime has no xrNegotiateLoaderRuntimeInterface")?;
    type Negotiate = unsafe extern "system" fn(*const xr::sys::NegotiateLoaderInfo, *mut xr::sys::NegotiateRuntimeRequest) -> xr::sys::Result;
    // SAFETY: the export's signature is the specification's.
    let negotiate: Negotiate = unsafe { std::mem::transmute(proc) };
    let info = xr::sys::NegotiateLoaderInfo {
        struct_type: xr::sys::LoaderInterfaceStructs::LOADER_INFO,
        struct_version: xr::sys::LOADER_INFO_STRUCT_VERSION as u32,
        struct_size: std::mem::size_of::<xr::sys::NegotiateLoaderInfo>(),
        min_interface_version: 1,
        max_interface_version: xr::sys::CURRENT_LOADER_RUNTIME_VERSION as u32,
        min_api_version: xr::Version::new(1, 0, 0),
        max_api_version: xr::Version::new(1, 1, 0xffff),
    };
    let mut request = xr::sys::NegotiateRuntimeRequest {
        struct_type: xr::sys::LoaderInterfaceStructs::RUNTIME_REQUEST,
        struct_version: xr::sys::RUNTIME_INFO_STRUCT_VERSION as u32,
        struct_size: std::mem::size_of::<xr::sys::NegotiateRuntimeRequest>(),
        runtime_interface_version: 0,
        runtime_api_version: xr::Version::new(0, 0, 0),
        get_instance_proc_addr: None,
    };
    // SAFETY: both structures are filled as the specification asks.
    let r = unsafe { negotiate(&info, &mut request) };
    if r != xr::sys::Result::SUCCESS {
        return Err(format!("runtime negotiation failed: {r:?}"));
    }
    let gipa = request.get_instance_proc_addr.ok_or("the runtime gave no xrGetInstanceProcAddr")?;
    // SAFETY: the runtime's own entry point.
    let entry = unsafe { xr::Entry::from_get_instance_proc_addr(gipa, &()) }.map_err(|e| format!("{e}"))?;
    Ok((entry, format!("{name} ({})", lib_path.display())))
}

#[cfg(not(windows))]
fn runtime_entry() -> Result<(xr::Entry, String), String> {
    Err("VR mode is built for Windows only so far".into())
}

/// The Steam Frame controllers' interaction profile extension (nul-terminated, as the
/// runtime takes extension names).
pub const FRAME_CONTROLLER: &[u8] = b"XR_VALVE_frame_controller_interaction\0";

/// Makes the instance and finds the headset: before the renderer exists ([`boot`]), and again
/// when the runtime went away and came back (vr/mod.rs `recover`).
pub fn open() -> Result<XrBoot, String> {
    let (entry, runtime) = runtime_entry()?;
    let available = entry.enumerate_extensions().map_err(|e| format!("extensions: {e}"))?;
    if !available.khr_vulkan_enable {
        return Err("the OpenXR runtime has no XR_KHR_vulkan_enable".into());
    }
    let mut exts = xr::ExtensionSet::default();
    exts.khr_vulkan_enable = true;
    // The lenses' hidden area, drawn as an occluder so nothing there is shaded (stereo.rs).
    exts.khr_visibility_mask = available.khr_visibility_mask;
    // The Steam Frame's controllers by their own interaction profile (vr/input.rs), where the
    // runtime has it [observed: SteamVR's runtime lists XR_VALVE_frame_controller_interaction;
    // without it the profile's paths were refused, rig 2026-12-16].
    if available.other.iter().any(|e| e.strip_suffix(b"\0").unwrap_or(e) == FRAME_CONTROLLER.strip_suffix(b"\0").unwrap_or(FRAME_CONTROLLER)) {
        exts.other.push(FRAME_CONTROLLER.to_vec());
    }
    // The hands' joints, which SteamVR makes from what the Steam Frame controllers sense of
    // each finger (vr/fingers.rs).
    exts.ext_hand_tracking = available.ext_hand_tracking;
    exts.ext_hand_tracking_data_source = available.ext_hand_tracking_data_source;
    let instance = entry
        .create_instance(
            &xr::ApplicationInfo {
                application_name: "NVForever VR",
                application_version: 1,
                engine_name: "NVForever",
                engine_version: 1,
                api_version: xr::Version::new(1, 0, 0),
            },
            &exts,
            &[],
            &(),
        )
        .map_err(|e| format!("xrCreateInstance: {e}"))?;
    let props = instance.properties().map_err(|e| format!("{e}"))?;
    let system = instance.system(xr::FormFactor::HEAD_MOUNTED_DISPLAY).map_err(|e| format!("no headset: {e}"))?;
    let blend = instance
        .enumerate_environment_blend_modes(system, VIEW_TYPE)
        .map_err(|e| format!("{e}"))?
        .first()
        .copied()
        .unwrap_or(xr::EnvironmentBlendMode::OPAQUE);
    let views = instance.enumerate_view_configuration_views(system, VIEW_TYPE).map_err(|e| format!("{e}"))?;
    let v = views.first().ok_or("no stereo views")?;
    let mut eye_size = UVec2::new(v.recommended_image_rect_width, v.recommended_image_rect_height);
    if let Some(px) = std::env::var("NVF_VR_EYE").ok().and_then(|s| s.trim().parse::<u32>().ok()) {
        eye_size = UVec2::splat(px.clamp(256, v.max_image_rect_width.min(v.max_image_rect_height)));
    }
    info!("VR: OpenXR runtime {} {} via {runtime}; headset eye {}x{}", props.runtime_name, props.runtime_version, eye_size.x, eye_size.y);
    Ok(XrBoot { instance, system, blend, eye_size })
}

/// [`open`], and registers the Vulkan extensions the runtime needs with Bevy's raw Vulkan
/// init.
pub fn boot(app: &mut App) -> Result<XrBoot, String> {
    let boot = open()?;
    let inst_exts = boot.instance.vulkan_legacy_instance_extensions(boot.system).map_err(|e| format!("{e}"))?;
    let dev_exts = boot.instance.vulkan_legacy_device_extensions(boot.system).map_err(|e| format!("{e}"))?;
    let leak = |s: &str| -> Vec<&'static CStr> {
        s.split_whitespace().filter(|n| !n.is_empty()).map(|n| &*Box::leak(CString::new(n).unwrap().into_boxed_c_str())).collect()
    };
    let (inst_list, dev_list) = (leak(&inst_exts), leak(&dev_exts));
    info!("VR: the runtime wants the Vulkan instance extensions [{inst_exts}], device extensions [{dev_exts}]");
    {
        use bevy::render::renderer::raw_vulkan_init::RawVulkanInitSettings;
        let mut settings = app.world_mut().get_resource_or_init::<RawVulkanInitSettings>();
        let inst = inst_list.clone();
        let dev = dev_list.clone();
        // SAFETY: the callbacks only add extensions the runtime asked for.
        unsafe {
            // On the instance itself, not by callback: a callback would keep the DLSS library's
            // instance from being made (vendor bevy_render raw_vulkan_init.rs).
            settings.add_instance_extensions(&inst);
            settings.add_create_device_callback(move |args, adapter, _| {
                let available: Vec<CString> = adapter
                    .shared_instance()
                    .raw_instance()
                    .enumerate_device_extension_properties(adapter.raw_physical_device())
                    .unwrap_or_default()
                    .iter()
                    .filter_map(|p| p.extension_name_as_c_str().ok().map(|c| c.to_owned()))
                    .collect();
                for e in &dev {
                    if !args.extensions.contains(e) {
                        if available.iter().any(|a| a.as_c_str() == *e) {
                            args.extensions.push(e);
                        } else {
                            warn!("VR: device extension {e:?} not available");
                        }
                    }
                }
            });
        }
    }
    Ok(boot)
}

/// The session as the main world keeps it.
#[derive(Resource)]
pub struct XrSession {
    pub session: xr::Session<xr::Vulkan>,
    pub waiter: xr::FrameWaiter,
    pub stage: xr::Space,
    pub view_space: xr::Space,
    pub running: bool,
    pub state: xr::SessionState,
}

// SAFETY: see `XrRenderParts`; the main world's systems use these one at a time.
unsafe impl Send for XrSession {}
unsafe impl Sync for XrSession {}

/// Creates the session on the renderer's Vulkan device, the stage space and the swapchains.
pub fn create_session(boot: &XrBoot, device: &bevy::render::renderer::RenderDevice, panel_size: UVec2) -> Result<(XrSession, XrRenderParts), String> {
    use wgpu::hal::api::Vulkan;
    let reqs = boot.instance.graphics_requirements::<xr::Vulkan>(boot.system).map_err(|e| format!("graphics requirements: {e}"))?;
    info!("VR: runtime accepts Vulkan {} to {}", reqs.min_api_version_supported, reqs.max_api_version_supported);
    let wgpu_device = device.wgpu_device();
    // SAFETY: the renderer's Vulkan device; the handles stay valid as long as the device.
    let (instance, physical, raw_device, family, index) = unsafe {
        let hal = wgpu_device.as_hal::<Vulkan>().ok_or("the renderer is not on Vulkan")?;
        (
            hal.shared_instance().raw_instance().handle().as_raw(),
            hal.raw_physical_device().as_raw(),
            hal.raw_device().handle().as_raw(),
            hal.queue_family_index(),
            hal.queue_index(),
        )
    };
    // SAFETY: legacy enable: the instance given was made with the runtime's extensions.
    let wanted = unsafe { boot.instance.vulkan_graphics_device(boot.system, instance as _) }.map_err(|e| format!("{e}"))?;
    if wanted as u64 != physical {
        warn!("VR: the runtime asks for another GPU than the renderer's; trying anyway");
    }
    // SAFETY: handles of the live device, its queue family and queue.
    let (session, waiter, stream) = unsafe {
        boot.instance.create_session::<xr::Vulkan>(
            boot.system,
            &xr::vulkan::SessionCreateInfo { instance: instance as _, physical_device: physical as _, device: raw_device as _, queue_family_index: family, queue_index: index },
        )
    }
    .map_err(|e| format!("xrCreateSession: {e}"))?;
    let stage = session
        .create_reference_space(xr::ReferenceSpaceType::STAGE, xr::Posef::IDENTITY)
        .or_else(|_| session.create_reference_space(xr::ReferenceSpaceType::LOCAL, xr::Posef::IDENTITY))
        .map_err(|e| format!("{e}"))?;
    let stage_render = session
        .create_reference_space(xr::ReferenceSpaceType::STAGE, xr::Posef::IDENTITY)
        .or_else(|_| session.create_reference_space(xr::ReferenceSpaceType::LOCAL, xr::Posef::IDENTITY))
        .map_err(|e| format!("{e}"))?;
    let view_space = session.create_reference_space(xr::ReferenceSpaceType::VIEW, xr::Posef::IDENTITY).map_err(|e| format!("{e}"))?;
    let formats = session.enumerate_swapchain_formats().map_err(|e| format!("{e}"))?;
    let (vk_format, format) = [(ash::vk::Format::R8G8B8A8_SRGB, wgpu::TextureFormat::Rgba8UnormSrgb), (ash::vk::Format::B8G8R8A8_SRGB, wgpu::TextureFormat::Bgra8UnormSrgb)]
        .into_iter()
        .find(|(f, _)| formats.contains(&(f.as_raw() as u32)))
        .ok_or_else(|| format!("no sRGB 8-bit swapchain format among {formats:?}"))?;
    let make_swapchain = |name: &str, size: UVec2| -> Result<EyeSwapchain, String> {
        let handle = session
            .create_swapchain(&xr::SwapchainCreateInfo {
                create_flags: xr::SwapchainCreateFlags::EMPTY,
                usage_flags: xr::SwapchainUsageFlags::COLOR_ATTACHMENT | xr::SwapchainUsageFlags::SAMPLED | xr::SwapchainUsageFlags::TRANSFER_DST,
                format: vk_format.as_raw() as u32,
                sample_count: 1,
                width: size.x,
                height: size.y,
                face_count: 1,
                array_size: 1,
                mip_count: 1,
            })
            .map_err(|e| format!("swapchain: {e}"))?;
        let images = handle.enumerate_images().map_err(|e| format!("{e}"))?;
        let mut views = Vec::new();
        for (i, raw) in images.into_iter().enumerate() {
            let label = format!("VR {name} image {i}");
            let hal_desc = wgpu::hal::TextureDescriptor {
                label: Some(&label),
                size: wgpu::Extent3d { width: size.x, height: size.y, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::wgt::TextureUses::COLOR_TARGET | wgpu::wgt::TextureUses::RESOURCE | wgpu::wgt::TextureUses::COPY_DST,
                memory_flags: wgpu::hal::MemoryFlags::empty(),
                view_formats: vec![],
            };
            // SAFETY: the runtime's image, alive until the swapchain is destroyed (with the session).
            let texture = unsafe {
                let hal = wgpu_device.as_hal::<Vulkan>().ok_or("the renderer is not on Vulkan")?;
                let hal_tex = hal.texture_from_raw(ash::vk::Image::from_raw(raw), &hal_desc, None, wgpu::hal::vulkan::TextureMemory::External);
                wgpu_device.create_texture_from_hal::<Vulkan>(
                    hal_tex,
                    &wgpu::TextureDescriptor {
                        label: Some(&label),
                        size: hal_desc.size,
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        format,
                        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                        view_formats: &[],
                    },
                    wgpu::wgt::TextureUses::UNINITIALIZED,
                )
            };
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            views.push(bevy::render::render_resource::TextureView::from(view));
            std::mem::forget(texture);
        }
        Ok(EyeSwapchain { handle, views, size, acquired: None })
    };
    let size = boot.eye_size;
    let eyes = [make_swapchain("eye 0", size)?, make_swapchain("eye 1", size)?];
    let panel = make_swapchain("interface panel", panel_size)?;
    let laser = make_swapchain("laser", UVec2::splat(4))?;
    info!("VR: session created, swapchains {}x{} {:?}, {} images per eye; interface panel {}x{}", size.x, size.y, format, eyes[0].views.len(), panel_size.x, panel_size.y);
    let max_layers = boot.instance.system_properties(boot.system).map_or(16, |p| p.graphics_properties.max_layer_count as usize);
    let parts = XrRenderParts { stream, eyes, panel, laser, stage: stage_render, blend: boot.blend, max_layers, begun: false, frames_ended: 0, wait_ms: (0.0, 0.0, 0) };
    let _ = super::EYE_FORMAT.set(format);
    Ok((XrSession { session, waiter, stage, view_space, running: false, state: xr::SessionState::IDLE }, parts))
}

/// The view of eye `eye` as Bevy's eye cameras want it, and as the projection layer is told.
#[derive(Clone, Copy, Debug, Default)]
pub struct EyeView {
    pub pose: xr::Posef,
    pub fov: xr::Fovf,
}

pub fn pose_to_transform(p: &xr::Posef, units_per_meter: f32) -> Transform {
    Transform {
        translation: Vec3::new(p.position.x, p.position.y, p.position.z) * units_per_meter,
        rotation: Quat::from_xyzw(p.orientation.x, p.orientation.y, p.orientation.z, p.orientation.w),
        scale: Vec3::ONE,
    }
}

/// The hidden area of eye `view` (`XR_KHR_visibility_mask`, the triangles the lens never shows),
/// as points on the plane one metre ahead (view space, x right, y up) and triangle indices;
/// `None` without the extension or with an empty mask.
pub fn hidden_area(instance: &xr::Instance, session: &xr::Session<xr::Vulkan>, view: u32) -> Option<(Vec<Vec2>, Vec<u32>)> {
    let ext = instance.exts().khr_visibility_mask.as_ref()?;
    let get = ext.get_visibility_mask;
    let blank = || xr::sys::VisibilityMaskKHR {
        ty: xr::sys::VisibilityMaskKHR::TYPE,
        next: std::ptr::null_mut(),
        vertex_capacity_input: 0,
        vertex_count_output: 0,
        vertices: std::ptr::null_mut(),
        index_capacity_input: 0,
        index_count_output: 0,
        indices: std::ptr::null_mut(),
    };
    let mut mask = blank();
    // SAFETY: the session's handle; capacities 0 ask for the counts only.
    let r = unsafe { get(session.as_raw(), VIEW_TYPE, view, xr::sys::VisibilityMaskTypeKHR::HIDDEN_TRIANGLE_MESH, &mut mask) };
    if r != xr::sys::Result::SUCCESS || mask.vertex_count_output == 0 || mask.index_count_output < 3 {
        info!("VR: eye {view}: no hidden area ({r:?}, {} points)", mask.vertex_count_output);
        return None;
    }
    let mut points = vec![xr::sys::Vector2f { x: 0.0, y: 0.0 }; mask.vertex_count_output as usize];
    let mut indices = vec![0u32; mask.index_count_output as usize];
    let mut full = blank();
    full.vertex_capacity_input = points.len() as u32;
    full.vertices = points.as_mut_ptr();
    full.index_capacity_input = indices.len() as u32;
    full.indices = indices.as_mut_ptr();
    // SAFETY: buffers of the capacities given, alive for the call.
    let r = unsafe { get(session.as_raw(), VIEW_TYPE, view, xr::sys::VisibilityMaskTypeKHR::HIDDEN_TRIANGLE_MESH, &mut full) };
    if r != xr::sys::Result::SUCCESS {
        warn!("VR: eye {view}: xrGetVisibilityMaskKHR returned {r:?}");
        return None;
    }
    points.truncate(full.vertex_count_output as usize);
    indices.truncate(full.index_count_output as usize - full.index_count_output as usize % 3);
    if indices.iter().any(|&i| i as usize >= points.len()) {
        warn!("VR: eye {view}: the hidden area's indices run past its points");
        return None;
    }
    Some((points.into_iter().map(|p| Vec2::new(p.x, p.y)).collect(), indices))
}
