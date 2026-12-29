//! Session and GPU calls run on one HandlerThread. Detached file jobs use
//! the document worker. The Java Surface outlives its
//! native window, which in turn outlives the wgpu surface.
use std::{
    cell::RefCell,
    ffi::{CString, c_void},
    num::NonZeroU64,
    panic::{AssertUnwindSafe, catch_unwind},
    ptr::NonNull,
};
use stonenote_core::{BlendMode, StrokeStyle, Tool, storage::DOCUMENT_FORMAT};
use stonenote_ink::Brush;
use stonenote_render::{Scene, Target};
use stonenote_session::{Command, InputMode, Session};
use wgpu::{
    rwh::{AndroidDisplayHandle, AndroidNdkWindowHandle},
    *,
};

type Ptr = *mut c_void;
unsafe extern "C" {
    fn ANativeWindow_fromSurface(env: Ptr, surface: Ptr) -> Ptr;
    fn ANativeWindow_release(window: Ptr);
    fn sn_buffer(env: Ptr, buffer: Ptr, required: i64) -> Ptr;
    fn sn_string(env: Ptr, text: *const u16, length: i32) -> Ptr;
    fn __android_log_write(
        priority: i32,
        tag: *const std::ffi::c_char,
        text: *const std::ffi::c_char,
    ) -> i32;
}

struct Window(NonNull<c_void>);
impl Drop for Window {
    fn drop(&mut self) {
        unsafe { ANativeWindow_release(self.0.as_ptr()) }
    }
}

struct Renderer {
    surface: Surface<'static>,
    device: Device,
    queue: Queue,
    scene: Scene,
    config: SurfaceConfiguration,
    _window: Window,
    density: f64,
}

fn fresh() -> Session {
    let mut session =
        Session::with_input(NonZeroU64::new(1_000_000_000).unwrap(), InputMode::PenOnly);
    session.set_pen_bindings(crate::pen::BINDINGS);
    session.set_eraser_preset(Tool::StrokeEraser { diameter_dip: 24 });
    session
}

impl Renderer {
    fn extent(&self) -> [f64; 2] {
        [self.config.width, self.config.height].map(|x| f64::from(x) / self.density)
    }

    fn new(
        window: Window,
        width: u32,
        height: u32,
        density: f64,
    ) -> Result<(Self, String), String> {
        let mut desc = InstanceDescriptor::new_without_display_handle();
        desc.backends = Backends::VULKAN;
        let instance = Instance::new(desc);
        // SAFETY: Window owns the acquired ANativeWindow reference. Field order
        // drops the surface first. On error, locals drop before the argument.
        let surface = unsafe {
            instance.create_surface_unsafe(SurfaceTargetUnsafe::RawHandle {
                raw_display_handle: Some(AndroidDisplayHandle::new().into()),
                raw_window_handle: AndroidNdkWindowHandle::new(window.0).into(),
            })
        }
        .map_err(|e| e.to_string())?;
        let adapter = pollster::block_on(instance.request_adapter(&RequestAdapterOptions {
            compatible_surface: Some(&surface),
            ..Default::default()
        }))
        .map_err(|e| e.to_string())?;
        // Android GPUs can expose only 16 KiB uniform bindings. The ink
        // pipelines need no optional features or desktop binding limits.
        let limits = Limits::downlevel_defaults().using_resolution(adapter.limits());
        let (device, queue) = pollster::block_on(adapter.request_device(&DeviceDescriptor {
            required_limits: limits,
            ..Default::default()
        }))
        .map_err(|e| e.to_string())?;
        let mut config = surface
            .get_default_config(&adapter, width, height)
            .ok_or("No surface formats")?;
        config.format = surface
            .get_capabilities(&adapter)
            .formats
            .into_iter()
            .find(|f| matches!(f, TextureFormat::Rgba8Unorm | TextureFormat::Bgra8Unorm))
            .ok_or("No non-sRGB 8-bit surface")?;
        config.present_mode = PresentMode::Fifo;
        config.desired_maximum_frame_latency = 2;
        surface.configure(&device, &config);
        let scene = Scene::new(device.clone(), queue.clone(), config.format);
        let info = format!(
            "Vulkan 路 {} 路 {:?}",
            adapter.get_info().name,
            config.format
        );
        Ok((
            Self {
                surface,
                device,
                queue,
                scene,
                config,
                _window: window,
                density,
            },
            info,
        ))
    }

    fn draw(&mut self, session: &mut Session) -> Result<i32, String> {
        let frame = match self.surface.get_current_texture() {
            CurrentSurfaceTexture::Success(f) | CurrentSurfaceTexture::Suboptimal(f) => f,
            CurrentSurfaceTexture::Timeout | CurrentSurfaceTexture::Occluded => return Ok(0),
            CurrentSurfaceTexture::Outdated | CurrentSurfaceTexture::Lost => {
                self.surface.configure(&self.device, &self.config);
                return Ok(0);
            }
            error => return Err(format!("Surface unavailable: {error:?}")),
        };
        self.scene.render(
            session.canvas(),
            Target {
                width: self.config.width,
                height: self.config.height,
                dpi: self.density,
                view: &frame.texture.create_view(&Default::default()),
                cursor_dip: session.cursor().filter(|_| session.canvas().has_contact()),
            },
        );
        self.queue.present(frame);
        session.presented();
        Ok(1)
    }
}

// Avoid exposing Rust pointers to Java. A renderer belongs to its looper.
thread_local! {
    static SESSION: RefCell<Session> = RefCell::new(fresh());
    static STATE: RefCell<Option<Renderer>> = const { RefCell::new(None) };
    static INFO: RefCell<String> = const { RefCell::new(String::new()) };
}

fn guard(f: impl FnOnce() -> Result<i32, String>) -> i32 {
    let msg = match catch_unwind(AssertUnwindSafe(f)) {
        Ok(Ok(v)) => return v,
        Ok(Err(e)) => e,
        Err(e) => e
            .downcast_ref::<String>()
            .cloned()
            .or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string()))
            .unwrap_or_else(|| "Native renderer panic".into()),
    };
    if let Ok(c) = CString::new(msg.as_str()) {
        unsafe {
            __android_log_write(6, c"StoneNote".as_ptr(), c.as_ptr());
        }
    }
    INFO.set(msg);
    -1
}

#[unsafe(no_mangle)]
extern "system" fn Java_com_pacelai_stonenote_runtime_NativeInk_open(
    env: Ptr,
    _: Ptr,
    surface: Ptr,
    w: i32,
    h: i32,
    dpi: f64,
) -> i32 {
    guard(|| {
        STATE.set(None);
        if w <= 0 || h <= 0 || !dpi.is_finite() || dpi <= 0. {
            return Err("Invalid target".into());
        }
        let window = Window(
            NonNull::new(unsafe { ANativeWindow_fromSurface(env, surface) })
                .ok_or("No Android surface")?,
        );
        let (renderer, info) = Renderer::new(window, w as u32, h as u32, dpi)?;
        INFO.set(info);
        SESSION.with_borrow_mut(Session::request_redraw);
        STATE.set(Some(renderer));
        Ok(1)
    })
}

fn java_string(env: Ptr, text: &str) -> Ptr {
    let units: Vec<_> = text.encode_utf16().take(1024).collect();
    unsafe { sn_string(env, units.as_ptr(), units.len() as i32) }
}

#[unsafe(no_mangle)]
extern "system" fn Java_com_pacelai_stonenote_runtime_NativeInk_info(env: Ptr, _: Ptr) -> Ptr {
    INFO.with_borrow(|msg| java_string(env, msg))
}

// Process-wide picker metadata, independent of any rendering looper or Session.
#[unsafe(no_mangle)]
extern "system" fn Java_com_pacelai_stonenote_runtime_NativeInk_formatName(
    env: Ptr,
    _: Ptr,
) -> Ptr {
    java_string(env, DOCUMENT_FORMAT.name)
}

#[unsafe(no_mangle)]
extern "system" fn Java_com_pacelai_stonenote_runtime_NativeInk_formatExtension(
    env: Ptr,
    _: Ptr,
) -> Ptr {
    java_string(env, DOCUMENT_FORMAT.extension)
}

#[unsafe(no_mangle)]
extern "system" fn Java_com_pacelai_stonenote_runtime_NativeInk_formatMimeType(
    env: Ptr,
    _: Ptr,
) -> Ptr {
    java_string(env, DOCUMENT_FORMAT.mime_type)
}

#[unsafe(no_mangle)]
extern "system" fn Java_com_pacelai_stonenote_runtime_NativeInk_formatVersion(
    _: Ptr,
    _: Ptr,
) -> i64 {
    i64::from(DOCUMENT_FORMAT.version)
}

#[unsafe(no_mangle)]
extern "system" fn Java_com_pacelai_stonenote_runtime_NativeInk_close(_: Ptr, _: Ptr) {
    guard(|| {
        STATE.set(None);
        SESSION.with_borrow_mut(Session::cancel);
        Ok(0)
    });
}

fn renderer(f: impl FnOnce(&mut Renderer, &mut Session) -> Result<i32, String>) -> i32 {
    guard(|| {
        STATE.with_borrow_mut(|state| {
            let renderer = state.as_mut().ok_or("Renderer closed")?;
            SESSION.with_borrow_mut(|session| f(renderer, session))
        })
    })
}

#[unsafe(no_mangle)]
extern "system" fn Java_com_pacelai_stonenote_runtime_NativeInk_draw(_: Ptr, _: Ptr) -> i32 {
    renderer(Renderer::draw)
}

#[unsafe(no_mangle)]
extern "system" fn Java_com_pacelai_stonenote_runtime_NativeInk_reset(_: Ptr, _: Ptr) -> i32 {
    renderer(|r, session| {
        *session = fresh();
        r.scene.clear();
        Ok(1)
    })
}

// Wire values are shared with Editor.kt. Only the rendering looper edits Session.
#[unsafe(no_mangle)]
extern "system" fn Java_com_pacelai_stonenote_runtime_NativeInk_edit(
    _: Ptr,
    _: Ptr,
    op: i32,
    argb: i32,
    width: f64,
    time: i64,
) -> i32 {
    renderer(|r, session| {
        match op {
            0 | 1 if (0.1..=32.).contains(&width) => {
                let [opacity, red, green, blue] = argb.to_be_bytes();
                let (brush, blend) = if op == 0 {
                    (
                        Brush::PressurePen {
                            min: width / 21.,
                            max: width,
                        },
                        BlendMode::Normal,
                    )
                } else {
                    (Brush::Fixed { width }, BlendMode::Multiply)
                };
                session.set_pen_style(StrokeStyle {
                    brush,
                    rgb: [red, green, blue],
                    opacity,
                    blend,
                });
                session.set_tool(Tool::Pen);
            }
            2 | 3 if (1.0..=256.).contains(&width) => {
                let diameter_dip = width.round() as u16;
                session.set_tool(if op == 2 {
                    Tool::StrokeEraser { diameter_dip }
                } else {
                    Tool::AreaEraser { diameter_dip }
                });
            }
            4..=6 => {
                let cmd = match op {
                    4 => Command::Undo,
                    5 => Command::Redo,
                    _ => Command::Clear,
                };
                session.command(cmd, time as u64, r.extent());
            }
            7 => session.set_input_mode(InputMode::PenOnly),
            8 => session.set_input_mode(InputMode::PenAndFinger),
            _ => return Err("Invalid editor command".into()),
        }
        Ok(i32::from(session.needs_redraw()))
    })
}

#[unsafe(no_mangle)]
extern "system" fn Java_com_pacelai_stonenote_runtime_NativeInk_pageInfo(
    env: Ptr,
    _: Ptr,
    buffer: Ptr,
) -> i32 {
    renderer(|r, session| {
        let bytes = crate::pages::info(session.canvas(), r.extent());
        let ptr = unsafe { sn_buffer(env, buffer, bytes.len() as i64) };
        if ptr.is_null() {
            return Err("Invalid page info buffer".into());
        }
        // SAFETY: The worker owns this writable direct buffer, capacity checked above.
        unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr.cast::<u8>(), bytes.len()) };
        Ok(1)
    })
}

#[unsafe(no_mangle)]
extern "system" fn Java_com_pacelai_stonenote_runtime_NativeInk_page(
    _: Ptr,
    _: Ptr,
    op: i32,
    layout: i64,
    index: i32,
    destination: i32,
    width: f64,
    height: f64,
    time: i64,
) -> i32 {
    renderer(|r, session| {
        let req = crate::pages::Request {
            op,
            layout: layout as u64,
            index,
            destination,
            mm: [width, height],
        };
        Ok(i32::from(req.apply(session, time as u64, r.extent())))
    })
}

#[unsafe(no_mangle)]
extern "system" fn Java_com_pacelai_stonenote_runtime_NativeInk_history(_: Ptr, _: Ptr) -> i32 {
    guard(|| {
        SESSION.with_borrow(|s| {
            Ok(i32::from(s.canvas().can_undo())
                | (i32::from(s.canvas().can_redo()) << 1)
                | (crate::files::modified(s) << 2))
        })
    })
}

#[unsafe(no_mangle)]
extern "system" fn Java_com_pacelai_stonenote_runtime_NativeInk_navigate(
    _: Ptr,
    _: Ptr,
    time: i64,
    x: f32,
    y: f32,
    next_x: f32,
    next_y: f32,
    scale: f64,
) -> i32 {
    renderer(|r, session| {
        let dip = |p: f32| f64::from(p) / r.density;
        session.navigate(
            time as u64,
            [x, y].map(dip),
            [next_x, next_y].map(dip),
            scale,
        );
        Ok(i32::from(session.needs_redraw()))
    })
}

// File calls also work between surfaces, e.g. while returning from a picker.
#[unsafe(no_mangle)]
extern "system" fn Java_com_pacelai_stonenote_runtime_NativeInk_captureFile(
    _: Ptr,
    _: Ptr,
    paged: u8,
    log: u8,
) -> i32 {
    guard(|| SESSION.with_borrow_mut(|s| crate::files::capture(s, paged != 0, log != 0)))
}

#[unsafe(no_mangle)]
extern "system" fn Java_com_pacelai_stonenote_runtime_NativeInk_finishFile(
    _: Ptr,
    _: Ptr,
    paged: u8,
    key: i32,
) -> i32 {
    guard(|| SESSION.with_borrow_mut(|s| crate::files::finish(s, paged != 0, key)))
}

#[unsafe(no_mangle)]
extern "system" fn Java_com_pacelai_stonenote_runtime_NativeInk_installFile(
    _: Ptr,
    _: Ptr,
    key: i32,
    replace: u8,
) -> i32 {
    guard(|| SESSION.with_borrow_mut(|s| crate::files::install(s, key, replace != 0)))
}

#[unsafe(no_mangle)]
extern "system" fn Java_com_pacelai_stonenote_runtime_NativeInk_fileKind(
    _: Ptr,
    _: Ptr,
    key: i32,
) -> i32 {
    guard(|| crate::files::kind(key))
}

#[unsafe(no_mangle)]
extern "system" fn Java_com_pacelai_stonenote_runtime_NativeInk_releaseFile(
    _: Ptr,
    _: Ptr,
    key: i32,
) -> i32 {
    guard(|| {
        crate::files::release(key);
        Ok(0)
    })
}

#[unsafe(no_mangle)]
extern "system" fn Java_com_pacelai_stonenote_runtime_NativeInk_transferFile(
    env: Ptr,
    _: Ptr,
    writing: u8,
    arg: i32,
    buffer: Ptr,
    length: i32,
) -> i32 {
    guard(|| {
        if !(1..=4096).contains(&length) {
            return Err("无效的临时文件路径。".into());
        }
        let p = unsafe { sn_buffer(env, buffer, i64::from(length)) };
        if p.is_null() {
            return Err("Invalid path buffer".into());
        }
        // SAFETY: the I/O thread owns this UTF-8 buffer throughout the call.
        let bytes = unsafe { std::slice::from_raw_parts(p.cast::<u8>(), length as usize) };
        let path = std::path::Path::new(std::str::from_utf8(bytes).map_err(|e| e.to_string())?);
        if writing != 0 {
            crate::files::write(arg, path)
        } else {
            crate::files::read(path, arg)
        }
    })
}

// Each call borrows a direct buffer exclusively for the duration of the batch.
#[unsafe(no_mangle)]
extern "system" fn Java_com_pacelai_stonenote_runtime_NativeInk_push(
    env: Ptr,
    _: Ptr,
    buffer: Ptr,
    count: i32,
    device: i32,
    pointer: i32,
) -> i32 {
    renderer(|r, session| {
        if !(1..=32768).contains(&count) {
            return Err("Invalid sample count".into());
        }
        let length = count as usize * crate::pen::ROW;
        let ptr = unsafe { sn_buffer(env, buffer, length as i64) };
        if ptr.is_null() {
            return Err("Invalid direct buffer".into());
        }
        // SAFETY: the worker exclusively owns this direct buffer and keeps it
        // alive for the duration of the call. sn_buffer checked its capacity.
        let bytes = unsafe { std::slice::from_raw_parts(ptr.cast::<u8>(), length) };
        crate::pen::push(session, r.density, device, pointer, bytes)
    })
}

#[unsafe(no_mangle)]
extern "system" fn Java_com_pacelai_stonenote_runtime_NativeInk_cancel(
    _: Ptr,
    _: Ptr,
    device: i32,
    all: u8,
) -> i32 {
    renderer(|_, session| {
        if all != 0 {
            session.cancel();
        } else {
            session.cancel_device(device as u64);
        }
        Ok(i32::from(session.needs_redraw()))
    })
}
