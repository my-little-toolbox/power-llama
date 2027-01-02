//! Runs the code of plugins: WebAssembly, that is compiled for this computer when the plugin is installed.
//!
//! A plugin only reaches its own memory, and what the program writes there: no file, no network, no clock.
//! What it returns may be anything.
//!
//! Texts and data go both ways as bytes in its memory. The program asks `power_alloc` for a place, that
//! the plugin then owns. The plugin answers with a place in the high half of a number and a size in the low
//! half, which stay right until the next call.

use std::fs;
use std::path::Path;
use std::sync::{Arc, LazyLock, Mutex, PoisonError, Weak};
use std::time::Duration;

use wasmtime::{
    Config, Engine, Instance, Module, Store, StoreLimits, StoreLimitsBuilder, WasmParams,
    WasmResults,
};

use crate::update::files;
use crate::update::install::sha256;

/// In bytes. Sound banks take hundreds of megabytes.
const LARGEST_MEMORY: usize = 1 << 30;
/// Places for functions.
const LARGEST_TABLE: usize = 1 << 20;
/// What a function may answer, in bytes.
const LARGEST_ANSWER: usize = 16 << 20;
/// How precisely the time of the calls is measured.
const TICK: Duration = Duration::from_millis(100);

static ENGINE: LazyLock<Engine> = LazyLock::new(|| {
    let mut config = Config::new();
    // A plugin that never answers is stopped.
    config.epoch_interruption(true);
    Engine::new(&config).expect("a processor that is supported")
});

/// The code of a plugin, ready to run.
#[derive(Clone)]
pub struct Code(Module);

impl Code {
    /// Takes the compiled code from `cache`, or compiles it and leaves it there. `name`: of the plugin.
    pub fn load(bytes: &[u8], cache: &Path, name: &str) -> Result<Self, String> {
        // Another version of the program may have another compiler.
        let mark = format!("{} {}", env!("CARGO_PKG_VERSION"), sha256(bytes));
        let file = format!("{name}.{}", sha256(mark.as_bytes()));
        if let Ok(compiled) = fs::read(cache.join(&file)) {
            // SAFETY: this folder is that of the program, which wrote this file: whoever can change it can
            // also change the program. The engine refuses what another version or processor compiled.
            if let Ok(module) = unsafe { Module::deserialize(&ENGINE, compiled) } {
                return Ok(Self(module));
            }
        }
        let module = Module::new(&ENGINE, bytes).map_err(|e| e.to_string())?;
        forget(cache, name);
        if let Ok(compiled) = module.serialize() {
            // Without room on the disk, the next launch compiles it again.
            let _ = files::write(cache, &file, &compiled);
        }
        Ok(Self(module))
    }

    pub fn has(&self, function: &str) -> bool {
        self.0.get_export(function).is_some()
    }

    pub fn start(&self) -> Result<Machine, String> {
        Machine::new(&self.0).map_err(|e| e.to_string())
    }
}

/// Removes what was compiled for a plugin.
pub fn forget(cache: &Path, name: &str) {
    for file in fs::read_dir(cache).into_iter().flatten().flatten() {
        let found = file.file_name();
        let found = found.to_str().and_then(|found| found.split_once('.'));
        if found.is_some_and(|(plugin, _)| plugin == name) {
            let _ = fs::remove_file(file.path());
        }
    }
}

/// Measures time as long as a machine exists: nothing wakes up a player that is stopped.
struct Clock;

impl Clock {
    fn get() -> Arc<Self> {
        static CLOCK: Mutex<Weak<Clock>> = Mutex::new(Weak::new());
        let mut clock = CLOCK.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(clock) = clock.upgrade() {
            return clock;
        }
        let new = Arc::new(Self);
        *clock = Arc::downgrade(&new);
        let seen = Arc::downgrade(&new);
        std::thread::spawn(move || {
            while seen.strong_count() > 0 {
                std::thread::sleep(TICK);
                ENGINE.increment_epoch();
            }
        });
        new
    }
}

/// A plugin that runs, with a memory of its own.
pub struct Machine {
    store: Store<StoreLimits>,
    instance: Instance,
    _clock: Arc<Clock>,
}

impl Machine {
    fn new(module: &Module) -> wasmtime::Result<Self> {
        let clock = Clock::get();
        // The sizes are those of each memory and of each table.
        let limits = StoreLimitsBuilder::new()
            .memory_size(LARGEST_MEMORY)
            .memories(1)
            .table_elements(LARGEST_TABLE)
            .tables(4);
        let mut store = Store::new(&ENGINE, limits.build());
        store.limiter(|limits| limits);
        store.set_epoch_deadline(ticks(Duration::from_secs(1)));
        // Nothing is given to it: one that asks for something does not start.
        let instance = Instance::new(&mut store, module, &[])?;
        // By convention, libraries prepare their memory there: those of Go do not work without it. It
        // shares the second above.
        if let Ok(initialize) = instance.get_typed_func::<(), ()>(&mut store, "_initialize") {
            initialize.call(&mut store, ())?;
        }
        Ok(Self {
            store,
            instance,
            _clock: clock,
        })
    }

    /// `limit`: the plugin is stopped after this time. It cannot be called again after an error.
    pub fn call<P: WasmParams, R: WasmResults>(
        &mut self,
        function: &str,
        parameters: P,
        limit: Duration,
    ) -> Result<R, String> {
        self.store.set_epoch_deadline(ticks(limit));
        let function = self
            .instance
            .get_typed_func::<P, R>(&mut self.store, function)
            .map_err(|e| e.to_string())?;
        let result = function.call(&mut self.store, parameters);
        result.map_err(|e| e.root_cause().to_string())
    }

    /// Copies bytes in its memory. Returns their place and their size.
    pub fn give(&mut self, bytes: &[u8]) -> Result<(u32, u32), String> {
        let size = u32::try_from(bytes.len()).map_err(|_| "too large")?;
        let place: u32 = self.call("power_alloc", size, Duration::from_secs(1))?;
        let memory = self
            .instance
            .get_memory(&mut self.store, "memory")
            .ok_or("no memory")?;
        memory
            .write(&mut self.store, place as usize, bytes)
            .map_err(|e| e.to_string())?;
        Ok((place, size))
    }

    /// All of it.
    pub fn memory(&mut self) -> Option<&mut [u8]> {
        let memory = self.instance.get_memory(&mut self.store, "memory")?;
        Some(memory.data_mut(&mut self.store))
    }

    /// What a function answered.
    pub fn read(&mut self, answer: u64) -> Result<&[u8], String> {
        let (place, size) = ((answer >> 32) as usize, answer as u32 as usize);
        if size > LARGEST_ANSWER {
            return Err("an answer that is too large".to_owned());
        }
        let memory = self
            .instance
            .get_memory(&mut self.store, "memory")
            .ok_or("no memory")?;
        let bytes = memory.data(&self.store).get(place..place + size);
        bytes.ok_or_else(|| "an answer out of its memory".to_owned())
    }
}

/// One more: the current one has already begun.
fn ticks(limit: Duration) -> u64 {
    limit.as_millis().div_ceil(TICK.as_millis()) as u64 + 1
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECOND: Duration = Duration::from_secs(1);

    const PLUGIN: &str = r#"(module
        (memory (export "memory") 1)
        (func (export "power_alloc") (param i32) (result i32) (i32.const 64))
        (func (export "same") (param i32 i32) (result i64)
            (i64.or (i64.shl (i64.extend_i32_u (local.get 0)) (i64.const 32))
                    (i64.extend_i32_u (local.get 1))))
        (func (export "forever") (loop (br 0)))
        (func (export "grow") (result i32) (memory.grow (i32.const 60000)))
        (func (export "broken") (unreachable)))"#;

    fn cache(name: &str) -> std::path::PathBuf {
        let name = format!("power-llama-machine-{name}-{}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        let _ = fs::remove_dir_all(&folder);
        folder
    }

    #[test]
    fn exchanges_bytes_and_stops_what_goes_wrong() {
        let cache = cache("calls");
        let code = Code::load(PLUGIN.as_bytes(), &cache, "test").unwrap();
        assert!(code.has("same") && !code.has("other"));
        let mut machine = code.start().unwrap();
        let place = machine.give(b"llama").unwrap();
        let answer: u64 = machine.call("same", place, SECOND).unwrap();
        assert_eq!(machine.read(answer).unwrap(), b"llama");
        assert!(machine.read(u64::MAX).is_err());
        assert!(machine.read((65_530 << 32) | 20).is_err());
        assert!(machine.give(&[0; 70_000]).is_err());
        // The limit of the memory.
        assert_eq!(machine.call::<(), i32>("grow", (), SECOND), Ok(-1));
        assert!(machine.call::<(), ()>("missing", (), SECOND).is_err());
        assert!(machine.call::<(), ()>("broken", (), SECOND).is_err());
        let mut machine = code.start().unwrap();
        let started = std::time::Instant::now();
        assert!(machine.call::<(), ()>("forever", (), TICK).is_err());
        assert!(started.elapsed() < 20 * TICK);
        let _ = fs::remove_dir_all(&cache);
    }

    #[test]
    fn limits_what_plugins_take() {
        let cache = cache("limits");
        let starts = |text: &str| {
            let code = Code::load(text.as_bytes(), &cache, "limits").unwrap();
            code.start().is_ok()
        };
        assert!(starts("(module (memory 1) (table 100 funcref))"));
        assert!(!starts("(module (memory 1) (memory 1))"));
        assert!(!starts("(module (memory 20000))"));
        assert!(!starts("(module (table 2000000 funcref))"));
        let tables = "(table 1 funcref)".repeat(5);
        assert!(!starts(&format!("(module {tables})")));
        let large = r#"(module (memory (export "memory") 300))"#;
        let code = Code::load(large.as_bytes(), &cache, "limits").unwrap();
        let mut machine = code.start().unwrap();
        assert!(machine.read(LARGEST_ANSWER as u64).is_ok());
        assert!(machine.read(LARGEST_ANSWER as u64 + 1).is_err());
        let _ = fs::remove_dir_all(&cache);
    }

    #[test]
    fn prepares_plugins_that_ask_for_it() {
        let cache = cache("initialize");
        let start = |text: &str| {
            let code = Code::load(text.as_bytes(), &cache, "initialize").unwrap();
            code.start()
        };
        // Each function adds its digit to those of the functions called before.
        let digit = |digit: u32| {
            format!(
                "(global.set $calls (i32.add (i32.mul (global.get $calls) (i32.const 10)) (i32.const {digit})))"
            )
        };
        let mut machine = start(&format!(
            r#"(module
                (global $calls (mut i32) (i32.const 0))
                (func $start {})
                (start $start)
                (func (export "_initialize") {})
                (func (export "calls") (result i32) {} (global.get $calls)))"#,
            digit(1),
            digit(2),
            digit(3)
        ))
        .unwrap();
        assert_eq!(machine.call::<(), i32>("calls", (), SECOND), Ok(123));
        assert_eq!(machine.call::<(), i32>("calls", (), SECOND), Ok(1233));

        assert!(start(r#"(module (func (export "_initialize") (unreachable)))"#).is_err());
        let started = std::time::Instant::now();
        assert!(start(r#"(module (func (export "_initialize") (loop (br 0))))"#).is_err());
        assert!(started.elapsed() < 3 * SECOND);

        // Something else with the same name is not called.
        let other = r#"(module (func (export "_initialize") (param i32) (unreachable)))"#;
        assert!(start(other).is_ok());
        assert!(start(r#"(module (memory (export "_initialize") 1))"#).is_ok());
        let _ = fs::remove_dir_all(&cache);
    }

    #[test]
    fn compiles_once() {
        let cache = cache("cache");
        let files = || {
            let files = fs::read_dir(&cache).into_iter().flatten().flatten();
            files.map(|file| file.path()).collect::<Vec<_>>()
        };
        Code::load(PLUGIN.as_bytes(), &cache, "test").unwrap();
        let [compiled] = &files()[..] else {
            panic!("one file");
        };
        let date = compiled.metadata().unwrap().modified().unwrap();
        Code::load(PLUGIN.as_bytes(), &cache, "test").unwrap();
        assert_eq!(compiled.metadata().unwrap().modified().unwrap(), date);
        // Damaged, or of another version of the compiler.
        fs::write(compiled, b"anything").unwrap();
        let code = Code::load(PLUGIN.as_bytes(), &cache, "test").unwrap();
        assert!(code.start().is_ok());
        assert!(fs::read(compiled).unwrap().len() > 100);
        // A new version of the plugin replaces the old one.
        Code::load(b"(module)", &cache, "test").unwrap();
        Code::load(b"(module)", &cache, "test-2").unwrap();
        assert_eq!(files().len(), 2);
        forget(&cache, "test");
        assert_eq!(files().len(), 1);
        assert!(Code::load(b"not a module", &cache, "bad").is_err());
        let _ = fs::remove_dir_all(&cache);
    }

    #[test]
    fn gives_nothing_to_plugins() {
        let cache = cache("imports");
        let asks = br#"(module (import "env" "open" (func)))"#;
        let code = Code::load(asks, &cache, "asks").unwrap();
        assert!(code.start().is_err());
        let _ = fs::remove_dir_all(&cache);
    }
}
