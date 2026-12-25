use boa_engine::vm::RuntimeLimits;
use boa_engine::{js_string, Context, Finalize, JsResult, JsValue, Source, Trace};
use boa_runtime::extensions::{
    Base64Extension, ConsoleExtension, EncodingExtension, StructuredCloneExtension,
};
use boa_runtime::{ConsoleState, Logger};
use serde::{Deserialize, Serialize};
use std::alloc::{GlobalAlloc, Layout, System};
use std::io::{self, Read};
use std::ptr::null_mut;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

const MAX_HARD_HEAP_BYTES: usize = 256 * 1024 * 1024;
const MAX_STDIN_BYTES: u64 = 32 * 1024 * 1024;
const MAX_CONSOLE_LINES: usize = 1_000;
const MAX_CONSOLE_BYTES: usize = 256 * 1024;

struct CountingAllocator;

static ALLOCATED_BYTES: AtomicUsize = AtomicUsize::new(0);
static HEAP_LIMIT_BYTES: AtomicUsize = AtomicUsize::new(MAX_HARD_HEAP_BYTES);

impl CountingAllocator {
    fn try_reserve(delta: usize) -> bool {
        let limit = HEAP_LIMIT_BYTES.load(Ordering::Relaxed);
        ALLOCATED_BYTES
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |cur| {
                let next = cur.checked_add(delta)?;
                if next <= limit {
                    Some(next)
                } else {
                    None
                }
            })
            .is_ok()
    }

    fn release(delta: usize) {
        let _ = ALLOCATED_BYTES.try_update(Ordering::Relaxed, Ordering::Relaxed, |cur| {
            Some(cur.saturating_sub(delta))
        });
    }
}

unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if !Self::try_reserve(layout.size()) {
            return null_mut();
        }
        let ptr = unsafe { System.alloc(layout) };
        if ptr.is_null() {
            Self::release(layout.size());
        }
        ptr
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        if !Self::try_reserve(layout.size()) {
            return null_mut();
        }
        let ptr = unsafe { System.alloc_zeroed(layout) };
        if ptr.is_null() {
            Self::release(layout.size());
        }
        ptr
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) };
        Self::release(layout.size());
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        if new_size > layout.size() {
            let extra = new_size - layout.size();
            if !Self::try_reserve(extra) {
                return null_mut();
            }
            let new_ptr = unsafe { System.realloc(ptr, layout, new_size) };
            if new_ptr.is_null() {
                Self::release(extra);
            }
            new_ptr
        } else {
            let new_ptr = unsafe { System.realloc(ptr, layout, new_size) };
            if !new_ptr.is_null() {
                Self::release(layout.size() - new_size);
            }
            new_ptr
        }
    }
}

#[global_allocator]
static GLOBAL_ALLOCATOR: CountingAllocator = CountingAllocator;

#[derive(Debug, Deserialize)]
struct RunnerRequest {
    script: String,
    config: serde_json::Value,
    profile_name: String,
}

#[derive(Debug, Serialize)]
struct RunnerResponse {
    ok: bool,
    config: Option<serde_json::Value>,
    error: Option<String>,
    console_logs: Vec<String>,
}

#[derive(Debug, Clone, Trace, Finalize)]
struct CapturingLogger {
    #[unsafe_ignore_trace]
    logs: Arc<Mutex<Vec<String>>>,
    #[unsafe_ignore_trace]
    total_bytes: Arc<AtomicUsize>,
}

impl CapturingLogger {
    fn new() -> Self {
        Self {
            logs: Arc::new(Mutex::new(Vec::new())),
            total_bytes: Arc::new(AtomicUsize::new(0)),
        }
    }

    fn push_line(&self, level: &str, msg: String) {
        let mut guard = match self.logs.lock() {
            Ok(g) => g,
            Err(_) => return,
        };
        if guard.len() >= MAX_CONSOLE_LINES {
            return;
        }
        let extra = if level.is_empty() { 0 } else { level.len() + 3 };
        let prev = self.total_bytes.load(Ordering::Relaxed);
        if prev.saturating_add(msg.len().saturating_add(extra)) > MAX_CONSOLE_BYTES {
            return;
        }
        let line = if level.is_empty() {
            msg
        } else {
            format!("[{level}] {msg}")
        };
        self.total_bytes.fetch_add(line.len(), Ordering::Relaxed);
        guard.push(line);
    }

    fn drain(&self) -> Vec<String> {
        self.logs
            .lock()
            .map(|mut g| std::mem::take(&mut *g))
            .unwrap_or_default()
    }
}

impl Logger for CapturingLogger {
    fn log(&self, msg: String, _state: &ConsoleState, _context: &mut Context) -> JsResult<()> {
        self.push_line("", msg);
        Ok(())
    }

    fn info(&self, msg: String, _state: &ConsoleState, _context: &mut Context) -> JsResult<()> {
        self.push_line("info", msg);
        Ok(())
    }

    fn warn(&self, msg: String, _state: &ConsoleState, _context: &mut Context) -> JsResult<()> {
        self.push_line("warn", msg);
        Ok(())
    }

    fn error(&self, msg: String, _state: &ConsoleState, _context: &mut Context) -> JsResult<()> {
        self.push_line("error", msg);
        Ok(())
    }

    fn debug(&self, msg: String, _state: &ConsoleState, _context: &mut Context) -> JsResult<()> {
        self.push_line("debug", msg);
        Ok(())
    }
}

fn execute_script(req: RunnerRequest) -> RunnerResponse {
    let logger = CapturingLogger::new();
    let mut context = Context::default();

    let mut limits = RuntimeLimits::default();
    limits.set_recursion_limit(512);
    limits.set_loop_iteration_limit(50_000_000);
    context.set_runtime_limits(limits);

    if let Err(err) = boa_runtime::register_extensions(
        (
            ConsoleExtension(logger.clone()),
            StructuredCloneExtension,
            Base64Extension,
            EncodingExtension,
        ),
        None,
        &mut context,
    ) {
        return RunnerResponse {
            ok: false,
            config: None,
            error: Some(format!("failed to register sandbox runtime: {err}")),
            console_logs: logger.drain(),
        };
    }

    let RunnerRequest {
        script,
        config,
        profile_name,
    } = req;
    if let Err(err) = context.eval(Source::from_bytes(script.as_bytes())) {
        return RunnerResponse {
            ok: false,
            config: None,
            error: Some(format!("script evaluation error: {err}")),
            console_logs: logger.drain(),
        };
    }
    drop(script);

    let main_fn = match context
        .global_object()
        .get(js_string!("main"), &mut context)
    {
        Ok(val) => match val.as_callable() {
            Some(obj) => obj,
            None => {
                return RunnerResponse {
                    ok: false,
                    config: None,
                    error: Some("global `main(config, profileName)` function not found".into()),
                    console_logs: logger.drain(),
                };
            }
        },
        Err(err) => {
            return RunnerResponse {
                ok: false,
                config: None,
                error: Some(format!("failed to look up `main`: {err}")),
                console_logs: logger.drain(),
            };
        }
    };

    let config_js = match JsValue::from_json(&config, &mut context) {
        Ok(v) => v,
        Err(err) => {
            return RunnerResponse {
                ok: false,
                config: None,
                error: Some(format!("failed to convert config to JS value: {err}")),
                console_logs: logger.drain(),
            };
        }
    };
    drop(config);
    let profile_js = JsValue::from(js_string!(profile_name));

    let result = match main_fn.call(
        &JsValue::undefined(),
        &[config_js, profile_js],
        &mut context,
    ) {
        Ok(v) => v,
        Err(err) => {
            return RunnerResponse {
                ok: false,
                config: None,
                error: Some(format!("main() threw error: {err}")),
                console_logs: logger.drain(),
            };
        }
    };

    let output_json = match result.to_json(&mut context) {
        Ok(Some(v)) if v.is_object() => v,
        Ok(Some(_)) | Ok(None) => {
            return RunnerResponse {
                ok: false,
                config: None,
                error: Some("main() must return a config object".into()),
                console_logs: logger.drain(),
            };
        }
        Err(err) => {
            return RunnerResponse {
                ok: false,
                config: None,
                error: Some(format!("failed to serialize main() return value: {err}")),
                console_logs: logger.drain(),
            };
        }
    };

    RunnerResponse {
        ok: true,
        config: Some(output_json),
        error: None,
        console_logs: logger.drain(),
    }
}

fn main() {
    if let Ok(mb_str) = std::env::var("RCLASH_SCRIPT_HEAP_LIMIT_MB") {
        if let Ok(mb) = mb_str.trim().parse::<usize>() {
            let bytes = mb
                .saturating_mul(1024 * 1024)
                .clamp(16 * 1024 * 1024, MAX_HARD_HEAP_BYTES);
            HEAP_LIMIT_BYTES.store(bytes, Ordering::Relaxed);
        }
    }

    let mut stdin_buf = String::new();
    if let Err(err) = io::stdin()
        .take(MAX_STDIN_BYTES + 1)
        .read_to_string(&mut stdin_buf)
    {
        let resp = RunnerResponse {
            ok: false,
            config: None,
            error: Some(format!("failed to read stdin: {err}")),
            console_logs: Vec::new(),
        };
        println!("{}", serde_json::to_string(&resp).unwrap_or_default());
        std::process::exit(1);
    }
    if stdin_buf.len() as u64 > MAX_STDIN_BYTES {
        let resp = RunnerResponse {
            ok: false,
            config: None,
            error: Some(format!("runner request exceeds {MAX_STDIN_BYTES} bytes")),
            console_logs: Vec::new(),
        };
        println!("{}", serde_json::to_string(&resp).unwrap_or_default());
        std::process::exit(1);
    }

    let req: RunnerRequest = match serde_json::from_str(&stdin_buf) {
        Ok(r) => r,
        Err(err) => {
            let resp = RunnerResponse {
                ok: false,
                config: None,
                error: Some(format!("invalid runner request JSON: {err}")),
                console_logs: Vec::new(),
            };
            println!("{}", serde_json::to_string(&resp).unwrap_or_default());
            std::process::exit(1);
        }
    };
    drop(stdin_buf);

    let resp = execute_script(req);
    let ok = resp.ok;
    println!("{}", serde_json::to_string(&resp).unwrap_or_default());
    if !ok {
        std::process::exit(2);
    }
}
