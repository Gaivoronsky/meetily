//! ONNX Runtime lets each session have workers of its own, and they spin for milliseconds after each piece of work, in the
//! hope for the next one. Here they sleep, and `threads` knows them.

use super::threads::Calm;
use ort::environment::{GlobalThreadPoolOptions, ThreadManager, ThreadWorker};
use ort::session::builder::SessionBuilder;
use std::sync::Mutex;
use std::thread::{Builder, JoinHandle};

/// Has to be called before the first session. All sessions without `with_workers` run on the thread that asks: the voice
/// detector wants four threads for work of a tenth of a millisecond, and nobody else can take them from it.
pub fn prepare() -> ort::Result<()> {
    static IS_READY: Mutex<bool> = Mutex::new(false);
    let mut is_ready = IS_READY.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if !*is_ready {
        let alone = GlobalThreadPoolOptions::default().with_intra_threads(1)?.with_inter_threads(1)?;
        if !ort::init().with_global_thread_pool(alone).commit()? {
            log::warn!("ONNX Runtime was used before it was ready, so some of its threads spin");
        }
        *is_ready = true;
    }
    Ok(())
}

/// For a large model. The thread that asks works too, and the others are calm unless somebody waits.
pub fn with_workers(session: SessionBuilder, threads: usize) -> ort::Result<SessionBuilder> {
    session.with_independent_thread_pool()?.with_intra_threads(threads)?.with_intra_op_spinning(false)?.with_thread_manager(Workers)
}

struct Workers;

impl ThreadManager for Workers {
    type Thread = JoinHandle<()>;

    fn create(&mut self, worker: ThreadWorker) -> ort::Result<Self::Thread> {
        let work = move || {
            let _calm = Calm::new();
            worker.work();
        };
        Builder::new().name("model".into()).spawn(work).map_err(ort::Error::wrap)
    }

    fn join(thread: Self::Thread) -> ort::Result<()> {
        thread.join().map_err(|_| ort::Error::new("A worker has panicked"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::effort::threads::names_of_calm_threads;
    use ort::session::Session;
    use ort::value::Tensor;

    /// A field of a message in the format of protocol buffers
    fn field(number: u8, content: &[u8]) -> Vec<u8> {
        [&[number << 3 | 2, content.len() as u8], content].concat()
    }

    /// Four numbers through `Relu`, see [onnx.proto](https://github.com/onnx/onnx/blob/main/onnx/onnx.proto)
    fn model() -> Vec<u8> {
        let value = |name: &[u8]| {
            let shape = field(2, &field(1, &[1 << 3, 4]));
            [field(1, name), field(2, &field(1, &[vec![1 << 3, 1], shape].concat()))].concat()
        };
        let node = [field(1, b"x"), field(2, b"y"), field(4, b"Relu")].concat();
        let graph = [field(1, &node), field(2, b"g"), field(11, &value(b"x")), field(12, &value(b"y"))].concat();
        [vec![1 << 3, 8], field(7, &graph), field(8, &[2 << 3, 13])].concat()
    }

    #[test]
    fn a_session_has_calm_workers_only_if_it_asks_for_them() {
        crate::ensure_onnx_runtime_available().unwrap();
        // Otherwise a session of another crate could have been the first
        assert!(!ort::init().commit().unwrap());
        let workers = || names_of_calm_threads().iter().filter(|name| *name == "model").count();
        // What the voice detector asks for
        let alone = Session::builder().unwrap().with_intra_threads(4).unwrap().commit_from_memory(&model()).unwrap();
        assert_eq!(workers(), 0);
        let mut session = with_workers(Session::builder().unwrap(), 4).unwrap().commit_from_memory(&model()).unwrap();
        let begun = std::time::Instant::now();
        while workers() < 3 && begun.elapsed().as_secs() < 20 {
            std::thread::yield_now();
        }
        assert_eq!(workers(), 3);
        let outputs = session.run(ort::inputs![Tensor::from_array(([4], vec![-1.0f32, 0.0, 1.0, 2.0])).unwrap()]).unwrap();
        assert_eq!(outputs["y"].try_extract_tensor::<f32>().unwrap().1, [0.0, 0.0, 1.0, 2.0]);
        drop(outputs);
        drop((alone, session));
        assert_eq!(workers(), 0);
    }
}
