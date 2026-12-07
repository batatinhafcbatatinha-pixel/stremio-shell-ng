//! The bits of libmpv's C API the app uses: the client (commands,
//! properties, events) and the OpenGL render API (mpv draws into the window's
//! GL area, under the transparent Web UI).

use std::ffi::{c_char, c_double, c_int, c_void, CStr, CString};

#[repr(C)]
pub struct Handle {
    _private: [u8; 0],
}
#[repr(C)]
pub struct RenderContext {
    _private: [u8; 0],
}

#[repr(C)]
pub struct Event {
    pub event_id: c_int,
    pub error: c_int,
    pub reply_userdata: u64,
    pub data: *mut c_void,
}

#[repr(C)]
pub struct EventProperty {
    pub name: *const c_char,
    pub format: c_int,
    pub data: *mut c_void,
}

#[repr(C)]
struct RenderParam {
    kind: c_int,
    data: *mut c_void,
}

#[repr(C)]
struct OpenGlInitParams {
    get_proc_address: unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_void,
    get_proc_address_ctx: *mut c_void,
}

#[repr(C)]
struct OpenGlFbo {
    fbo: c_int,
    w: c_int,
    h: c_int,
    internal_format: c_int,
}

pub const FORMAT_STRING: c_int = 1;
pub const FORMAT_FLAG: c_int = 3;
pub const FORMAT_INT64: c_int = 4;
pub const FORMAT_DOUBLE: c_int = 5;

pub const EVENT_NONE: c_int = 0;
pub const EVENT_SHUTDOWN: c_int = 1;
pub const EVENT_PROPERTY_CHANGE: c_int = 22;

const RENDER_PARAM_INVALID: c_int = 0;
const RENDER_PARAM_API_TYPE: c_int = 1;
const RENDER_PARAM_OPENGL_INIT_PARAMS: c_int = 2;
const RENDER_PARAM_OPENGL_FBO: c_int = 3;
const RENDER_PARAM_FLIP_Y: c_int = 4;

#[link(name = "mpv")]
extern "C" {
    fn mpv_create() -> *mut Handle;
    fn mpv_initialize(ctx: *mut Handle) -> c_int;
    fn mpv_terminate_destroy(ctx: *mut Handle);
    fn mpv_set_option_string(ctx: *mut Handle, name: *const c_char, data: *const c_char) -> c_int;
    fn mpv_set_property_string(ctx: *mut Handle, name: *const c_char, data: *const c_char)
        -> c_int;
    fn mpv_command_async(ctx: *mut Handle, reply: u64, args: *mut *const c_char) -> c_int;
    fn mpv_observe_property(
        ctx: *mut Handle,
        reply: u64,
        name: *const c_char,
        format: c_int,
    ) -> c_int;
    fn mpv_wait_event(ctx: *mut Handle, timeout: c_double) -> *mut Event;
    fn mpv_render_context_create(
        res: *mut *mut RenderContext,
        mpv: *mut Handle,
        params: *mut RenderParam,
    ) -> c_int;
    fn mpv_render_context_set_update_callback(
        ctx: *mut RenderContext,
        callback: Option<unsafe extern "C" fn(*mut c_void)>,
        data: *mut c_void,
    );
    fn mpv_render_context_render(ctx: *mut RenderContext, params: *mut RenderParam) -> c_int;
    fn mpv_render_context_free(ctx: *mut RenderContext);
}

/// The player. libmpv's client API is thread-safe: the event thread and the
/// GTK thread share it.
#[derive(Clone, Copy)]
pub struct Mpv(pub *mut Handle);
unsafe impl Send for Mpv {}
unsafe impl Sync for Mpv {}

fn c(text: &str) -> CString {
    CString::new(text.replace('\0', "")).unwrap()
}

impl Mpv {
    pub fn new(options: &[(&str, &str)]) -> Option<Mpv> {
        // SAFETY: plain libmpv calls on a handle we own.
        unsafe {
            let handle = mpv_create();
            if handle.is_null() {
                return None;
            }
            for (name, value) in options {
                mpv_set_option_string(handle, c(name).as_ptr(), c(value).as_ptr());
            }
            if mpv_initialize(handle) < 0 {
                mpv_terminate_destroy(handle);
                return None;
            }
            Some(Mpv(handle))
        }
    }

    pub fn set(&self, name: &str, value: &str) {
        // SAFETY: valid handle and NUL-terminated strings.
        unsafe {
            mpv_set_property_string(self.0, c(name).as_ptr(), c(value).as_ptr());
        }
    }

    /// Asynchronous, like the Android app: a slow loadfile never blocks the UI.
    pub fn command(&self, args: &[String]) {
        let owned: Vec<CString> = args.iter().map(|arg| c(arg)).collect();
        let mut pointers: Vec<*const c_char> = owned.iter().map(|arg| arg.as_ptr()).collect();
        pointers.push(std::ptr::null());
        // SAFETY: NULL-terminated array of valid strings, copied by mpv.
        unsafe {
            mpv_command_async(self.0, 0, pointers.as_mut_ptr());
        }
    }

    pub fn observe(&self, name: &str, format: i64) {
        // SAFETY: valid handle and name.
        unsafe {
            mpv_observe_property(self.0, 0, c(name).as_ptr(), format as c_int);
        }
    }

    /// Blocks until the next event (the event thread only).
    pub fn wait_event(&self) -> &Event {
        // SAFETY: mpv returns a pointer valid until the next wait_event call.
        unsafe { &*mpv_wait_event(self.0, -1.0) }
    }

    pub fn destroy(self) {
        // SAFETY: last use of the handle.
        unsafe { mpv_terminate_destroy(self.0) }
    }
}

/// A property change as (name, kind, text) for the core's bridge
/// (kind: bool, long, double, string), or None for a format it does not use.
pub fn property_text(event: &Event) -> Option<(String, &'static str, String)> {
    // SAFETY: mpv fills `data` with an mpv_event_property for property events.
    unsafe {
        let property = &*(event.data as *const EventProperty);
        let name = CStr::from_ptr(property.name).to_string_lossy().into_owned();
        if property.data.is_null() {
            return None;
        }
        match property.format {
            FORMAT_FLAG => Some((
                name,
                "bool",
                (*(property.data as *const c_int) != 0).to_string(),
            )),
            FORMAT_INT64 => Some((name, "long", (*(property.data as *const i64)).to_string())),
            FORMAT_DOUBLE => Some((name, "double", (*(property.data as *const f64)).to_string())),
            FORMAT_STRING => {
                let text = *(property.data as *const *const c_char);
                if text.is_null() {
                    None
                } else {
                    Some((
                        name,
                        "string",
                        CStr::from_ptr(text).to_string_lossy().into_owned(),
                    ))
                }
            }
            _ => None,
        }
    }
}

/// mpv drawing into the current OpenGL context (GtkGLArea's).
pub struct Renderer(*mut RenderContext);

unsafe extern "C" fn get_proc_address(_: *mut c_void, name: *const c_char) -> *mut c_void {
    gl_proc_address(name)
}

/// GL functions through EGL (Wayland, and X11 on newer GTK) or GLX.
pub unsafe fn gl_proc_address(name: *const c_char) -> *mut c_void {
    type Loader = unsafe extern "C" fn(*const c_char) -> *mut c_void;
    static mut LOADERS: Option<(Option<Loader>, Option<Loader>)> = None;
    #[allow(static_mut_refs)]
    let loaders = LOADERS.get_or_insert_with(|| {
        let find = |library: &str, symbol: &str| -> Option<Loader> {
            let library = c(library);
            let symbol = c(symbol);
            let handle = libc::dlopen(library.as_ptr(), libc::RTLD_NOW | libc::RTLD_GLOBAL);
            if handle.is_null() {
                return None;
            }
            let address = libc::dlsym(handle, symbol.as_ptr());
            (!address.is_null()).then(|| std::mem::transmute::<*mut c_void, Loader>(address))
        };
        (
            find("libEGL.so.1", "eglGetProcAddress"),
            find("libGL.so.1", "glXGetProcAddressARB"),
        )
    });
    for loader in [loaders.0, loaders.1].into_iter().flatten() {
        let address = loader(name);
        if !address.is_null() {
            return address;
        }
    }
    libc::dlsym(libc::RTLD_DEFAULT, name)
}

impl Renderer {
    /// Call with the GL context current. `on_update` runs on mpv's thread
    /// whenever there is a new frame to draw.
    pub fn new(mpv: Mpv, on_update: Box<dyn Fn() + Send>) -> Option<Renderer> {
        unsafe extern "C" fn update(data: *mut c_void) {
            let callback = &*(data as *const Box<dyn Fn() + Send>);
            callback();
        }
        let api = c("opengl");
        let mut init = OpenGlInitParams {
            get_proc_address,
            get_proc_address_ctx: std::ptr::null_mut(),
        };
        let mut params = [
            RenderParam {
                kind: RENDER_PARAM_API_TYPE,
                data: api.as_ptr() as *mut c_void,
            },
            RenderParam {
                kind: RENDER_PARAM_OPENGL_INIT_PARAMS,
                data: &mut init as *mut _ as *mut c_void,
            },
            RenderParam {
                kind: RENDER_PARAM_INVALID,
                data: std::ptr::null_mut(),
            },
        ];
        let mut context = std::ptr::null_mut();
        // SAFETY: valid parameter list; the callback box lives for the program.
        unsafe {
            if mpv_render_context_create(&mut context, mpv.0, params.as_mut_ptr()) < 0 {
                return None;
            }
            let callback: &'static Box<dyn Fn() + Send> = Box::leak(Box::new(on_update));
            mpv_render_context_set_update_callback(
                context,
                Some(update),
                callback as *const _ as *mut c_void,
            );
        }
        Some(Renderer(context))
    }

    pub fn render(&self, fbo: i32, width: i32, height: i32) {
        let mut target = OpenGlFbo {
            fbo,
            w: width,
            h: height,
            internal_format: 0,
        };
        let mut flip: c_int = 1;
        let mut params = [
            RenderParam {
                kind: RENDER_PARAM_OPENGL_FBO,
                data: &mut target as *mut _ as *mut c_void,
            },
            RenderParam {
                kind: RENDER_PARAM_FLIP_Y,
                data: &mut flip as *mut _ as *mut c_void,
            },
            RenderParam {
                kind: RENDER_PARAM_INVALID,
                data: std::ptr::null_mut(),
            },
        ];
        // SAFETY: the GL context is current (GtkGLArea's render signal).
        unsafe {
            mpv_render_context_render(self.0, params.as_mut_ptr());
        }
    }
}

impl Drop for Renderer {
    fn drop(&mut self) {
        // SAFETY: freed once, with the GL context current.
        unsafe { mpv_render_context_free(self.0) }
    }
}
