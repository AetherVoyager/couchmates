//! libmpv OpenGL render API, using the same context as eframe.
//! See mpv v0.42.0 include/mpv/render_gl.h and include/mpv/render.h.
//! No native player pointer crosses into egui's deferred paint callback.
use super::{Api, Handle, Param};
use eframe::{
    egui, egui_glow,
    glow::{self, HasContext},
};
use std::{
    cell::RefCell,
    ffi::{CStr, c_char, c_int, c_void},
    ptr::{self, NonNull},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

type Resolver = Arc<dyn Fn(&CStr) -> *const c_void + Send + Sync>;
#[derive(Clone)]
struct Display {
    gl: Arc<glow::Context>,
    resolve: Resolver,
}
thread_local! {
    static DISPLAY:RefCell<Option<Display>>=const{RefCell::new(None)};
}

/// Call once when creating the eframe app. Other threads and headless tests
/// continue to use software rendering. A forced fallback helps diagnose drivers.
pub fn install_graphics(cc: &eframe::CreationContext<'_>) {
    shutdown_graphics();
    if std::env::var_os("COUCHMATES_SOFTWARE_VIDEO").is_some() {
        return;
    }
    if let (Some(gl), Some(resolve)) = (&cc.gl, &cc.get_proc_address)
        && gl.version().major >= 3
    {
        DISPLAY.set(Some(Display { gl: gl.clone(), resolve: resolve.clone() }));
    }
}

/// Call after dropping the active player and before eframe destroys GL.
pub fn shutdown_graphics() {
    DISPLAY.set(None);
}

/// True for a software OpenGL driver: a PC without a GPU driver, a VM or a
/// remote desktop session. These break mpv's full shader pipeline (Mesa
/// llvmpipe shows black frames, or green ones after a resize, in the mpv
/// player itself too), so the player uses mpv's simple pipeline instead.
pub(super) fn software_driver() -> bool {
    DISPLAY.with_borrow(|display| {
        display.as_ref().is_some_and(|d| {
            // SAFETY: a read-only query on the UI thread's current context.
            let renderer = unsafe { d.gl.get_parameter_string(glow::RENDERER) }.to_ascii_lowercase();
            ["llvmpipe", "softpipe", "swrast", "gdi generic", "basic render"].iter().any(|s| renderer.contains(s))
        })
    })
}

#[repr(C)]
struct Init {
    lookup: unsafe extern "C" fn(Handle, *const c_char) -> Handle,
    user: Handle,
}
#[repr(C)]
struct Fbo {
    id: c_int,
    width: c_int,
    height: c_int,
    format: c_int,
}

unsafe extern "C" fn lookup(user: Handle, name: *const c_char) -> Handle {
    if user.is_null() || name.is_null() {
        return ptr::null_mut();
    }
    // SAFETY: user points to our boxed resolver until the renderer is freed.
    // libmpv supplies a NUL-terminated function name for the duration of this call.
    let (resolve, name) = unsafe { (&*user.cast::<Resolver>(), CStr::from_ptr(name)) };
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| resolve(name).cast_mut())).unwrap_or(ptr::null_mut())
}

pub(super) struct Target {
    gl: Arc<glow::Context>,
    resolve: Box<Resolver>,
    fbo: glow::Framebuffer,
    color: glow::Renderbuffer,
    size: [i32; 2],
    alive: Arc<AtomicBool>,
}

impl Target {
    pub(super) fn new() -> Option<Self> {
        let Display { gl, resolve } = DISPLAY.with_borrow(Clone::clone)?;
        // SAFETY: only the owning UI thread has a Display. eframe keeps its GL
        // context current for App::ui. Check attachment support before using mpv.
        unsafe {
            let fbo = gl.create_framebuffer().ok()?;
            let Ok(color) = gl.create_renderbuffer() else {
                gl.delete_framebuffer(fbo);
                return None;
            };
            let mut target = Self {
                gl,
                resolve: Box::new(resolve),
                fbo,
                color,
                size: [0; 2],
                alive: Arc::new(AtomicBool::new(true)),
            };
            target.resize([16, 16]).ok()?;
            Some(target)
        }
    }

    pub(super) fn create(&mut self, api: &Api, handle: NonNull<c_void>) -> Option<NonNull<c_void>> {
        let mut init = Init { lookup, user: ptr::from_mut(self.resolve.as_mut()).cast() };
        let mut params =
            [Param::text(1, c"opengl"), Param { kind: 2, data: ptr::from_mut(&mut init).cast() }, Param::end()];
        let mut renderer = ptr::null_mut();
        // SAFETY: mpv reads the terminated parameter array synchronously. The
        // resolver stays stable even if Player moves. No GL calls on workers.
        unsafe {
            self.defaults();
            if (api.create_renderer)(&mut renderer, handle.as_ptr(), params.as_mut_ptr()) < 0 {
                return None;
            }
        }
        NonNull::new(renderer)
    }

    unsafe fn defaults(&self) {
        // SAFETY: reset bindings left by the previous egui pass before mpv.
        unsafe {
            let gl = &self.gl;
            gl.disable(glow::SCISSOR_TEST);
            gl.disable(glow::BLEND);
            gl.use_program(None);
            gl.bind_vertex_array(None);
            gl.bind_buffer(glow::ARRAY_BUFFER, None);
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, None);
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 4);
        }
    }

    fn resize(&mut self, size: [i32; 2]) -> Result<(), ()> {
        let gl = &self.gl;
        // SAFETY: called only with the same current context used at creation.
        unsafe {
            let max = gl.get_parameter_i32(glow::MAX_RENDERBUFFER_SIZE);
            if size.iter().any(|d| *d <= 0 || *d > max) {
                return Err(());
            }
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.fbo));
            gl.bind_renderbuffer(glow::RENDERBUFFER, Some(self.color));
            gl.renderbuffer_storage(glow::RENDERBUFFER, glow::RGBA8, size[0], size[1]);
            gl.framebuffer_renderbuffer(
                glow::FRAMEBUFFER,
                glow::COLOR_ATTACHMENT0,
                glow::RENDERBUFFER,
                Some(self.color),
            );
            let valid = gl.check_framebuffer_status(glow::FRAMEBUFFER) == glow::FRAMEBUFFER_COMPLETE;
            gl.bind_renderbuffer(glow::RENDERBUFFER, None);
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            if !valid || gl.get_error() != glow::NO_ERROR {
                return Err(());
            }
        }
        self.size = size;
        Ok(())
    }

    pub(super) fn paint(
        &mut self,
        api: &Api,
        renderer: NonNull<c_void>,
        ui: &egui::Ui,
        rect: egui::Rect,
    ) -> Result<(), ()> {
        let size = (rect.size() * ui.ctx().pixels_per_point()).round();
        let size = [size.x as i32, size.y as i32];
        if size.iter().any(|n| *n <= 0) {
            return Ok(());
        }
        let resized = self.size != size;
        if resized {
            self.resize(size)?;
        }
        // SAFETY: each MPV_RENDER_PARAM points to the corresponding native
        // value, valid until render returns. Flip for bottom-up GL presentation.
        unsafe {
            self.defaults();
            if (api.update)(renderer.as_ptr()) & 1 != 0 || resized {
                let mut fbo =
                    Fbo { id: self.fbo.0.get() as i32, width: size[0], height: size[1], format: glow::RGBA8 as i32 };
                let mut flip = 1_i32;
                let mut block = 0_i32;
                let mut params = [
                    Param { kind: 3, data: ptr::from_mut(&mut fbo).cast() },
                    Param { kind: 4, data: ptr::from_mut(&mut flip).cast() },
                    Param { kind: 12, data: ptr::from_mut(&mut block).cast() },
                    Param::end(),
                ];
                let code = (api.render)(renderer.as_ptr(), params.as_mut_ptr());
                self.gl.bind_framebuffer(glow::FRAMEBUFFER, None);
                if code < 0 {
                    return Err(());
                }
            }
        }

        let alive = self.alive.clone();
        let source = self.fbo;
        let gl_id = Arc::as_ptr(&self.gl) as usize;
        let callback = egui_glow::CallbackFn::new(move |info, painter| {
            // The window can be closed or a different episode opened between
            // layout and paint. Never use a deleted or foreign framebuffer.
            let gl = painter.gl();
            if !alive.load(Ordering::Acquire) || Arc::as_ptr(gl) as usize != gl_id {
                return;
            }
            let dest = info.viewport_in_pixels();
            let x = dest.left_px;
            let y = dest.from_bottom_px;
            // SAFETY: callbacks run on this same context's paint thread. Keep
            // egui's scissor for clipping and restore the read binding.
            unsafe {
                gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(source));
                gl.blit_framebuffer(
                    0,
                    0,
                    size[0],
                    size[1],
                    x,
                    y,
                    x + dest.width_px,
                    y + dest.height_px,
                    glow::COLOR_BUFFER_BIT,
                    glow::NEAREST,
                );
                gl.bind_framebuffer(glow::READ_FRAMEBUFFER, painter.intermediate_fbo());
            }
        });
        ui.painter().add(egui::PaintCallback { rect, callback: Arc::new(callback) });
        Ok(())
    }
}

impl Drop for Target {
    fn drop(&mut self) {
        self.alive.store(false, Ordering::Release);
        // SAFETY: Player frees the renderer before dropping this target.
        unsafe {
            self.gl.delete_framebuffer(self.fbo);
            self.gl.delete_renderbuffer(self.color);
        }
    }
}
