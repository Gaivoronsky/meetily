//! Calm threads have the QoS class `background`, which is the only one that macOS keeps on the efficiency cores: those with
//! `utility` get fast ones if they are free. A thread does not take over the class of the one that starts it, so each makes
//! itself calm. Another thread cannot change its class, but lift it with an override, also in the middle of its work, see
//! `pthread/qos.h`.

use libc::{c_int, c_void, pthread_t, qos_class_t};
use std::marker::PhantomData;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard};

const FAST: qos_class_t = qos_class_t::QOS_CLASS_USER_INITIATED;
const CALM: qos_class_t = qos_class_t::QOS_CLASS_BACKGROUND;

extern "C" {
    fn pthread_override_qos_class_start_np(thread: pthread_t, class: qos_class_t, priority: c_int) -> *mut c_void;
    fn pthread_override_qos_class_end_np(lift: *mut c_void) -> c_int;
    fn dispatch_get_global_queue(class: isize, flags: usize) -> *mut c_void;
    fn dispatch_apply_f(count: usize, queue: *mut c_void, context: *mut c_void, work: extern "C" fn(*mut c_void, usize));
}

static KNOWN: Mutex<Known> = Mutex::new(Known { needs: 0, threads: Vec::new() });

struct Known {
    /// How many `Lifted` there are
    needs: usize,
    /// The calm threads, each with its lift while there is a need
    threads: Vec<(pthread_t, Option<Lift>)>,
}

fn known() -> MutexGuard<'static, Known> {
    KNOWN.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

struct Lift(*mut c_void);

// Any thread may end it
unsafe impl Send for Lift {}

impl Lift {
    fn new(thread: pthread_t) -> Option<Self> {
        let lift = unsafe { pthread_override_qos_class_start_np(thread, FAST, 0) };
        (!lift.is_null()).then_some(Self(lift))
    }
}

impl Drop for Lift {
    fn drop(&mut self) {
        unsafe { pthread_override_qos_class_end_np(self.0) };
    }
}

/// All calm threads are on the fast cores while one of these lives, also those that begin meanwhile.
pub struct Lifted(());

impl Lifted {
    pub fn new() -> Self {
        let mut known = known();
        known.needs += 1;
        if known.needs == 1 {
            known.threads.iter_mut().for_each(|(thread, lift)| *lift = Lift::new(*thread));
        }
        Self(())
    }
}

impl Drop for Lifted {
    fn drop(&mut self) {
        let mut known = known();
        known.needs -= 1;
        if known.needs == 0 {
            known.threads.iter_mut().for_each(|(_, lift)| *lift = None);
        }
    }
}

/// The thread that makes this is calm for so long. It can be one of a pool, so it gets back the class that it had.
pub struct Calm {
    before: qos_class_t,
    here: PhantomData<*const ()>,
}

impl Calm {
    pub fn new() -> Self {
        let this = unsafe { libc::pthread_self() };
        let mut before = qos_class_t::QOS_CLASS_DEFAULT;
        unsafe { libc::pthread_get_qos_class_np(this, &mut before, std::ptr::null_mut()) };
        {
            let mut known = known();
            let lift = if known.needs > 0 { Lift::new(this) } else { None };
            known.threads.push((this, lift));
        }
        unsafe { libc::pthread_set_qos_class_self_np(CALM, 0) };
        Self { before, here: PhantomData }
    }
}

impl Drop for Calm {
    fn drop(&mut self) {
        // First, so that nobody waits for a slow thread that has the lock
        unsafe { libc::pthread_set_qos_class_self_np(self.before, 0) };
        let this = unsafe { libc::pthread_self() };
        let mut known = known();
        // One of them can be in another one
        if let Some(last) = known.threads.iter().rposition(|(thread, _)| *thread == this) {
            known.threads.remove(last);
        }
    }
}

/// Whether this thread is calm, and nobody waits for anything
fn is_calm() -> bool {
    let this = unsafe { libc::pthread_self() };
    let known = known();
    known.needs == 0 && known.threads.iter().any(|(thread, _)| *thread == this)
}

struct Step<'a> {
    task: &'a (dyn Fn(usize) + Sync),
    count: usize,
    next: AtomicUsize,
    has_failed: AtomicBool,
}

/// Runs `task` with each number below `count`, on this thread and on `threads - 1` others. TinyASR has workers of its own,
/// but those spin after each of its short steps, and nobody can make them calm. Grand Central Dispatch has threads for each
/// class, so the next step of calm work is fast if somebody waits meanwhile.
pub fn in_parallel(threads: usize, count: usize, task: &(dyn Fn(usize) + Sync)) {
    extern "C" fn work(step: *mut c_void, _: usize) {
        let step = unsafe { &*(step as *const Step) };
        let numbers = std::iter::repeat_with(|| step.next.fetch_add(1, Ordering::Relaxed)).take_while(|number| *number < step.count);
        // C cannot pass a panic on
        if catch_unwind(AssertUnwindSafe(|| numbers.for_each(step.task))).is_err() {
            step.has_failed.store(true, Ordering::Relaxed);
        }
    }

    let mut step = Step { task, count, next: AtomicUsize::new(0), has_failed: AtomicBool::new(false) };
    let class = if is_calm() { CALM } else { FAST };
    // Returns when all is done, so nothing uses the step afterwards
    unsafe { dispatch_apply_f(threads.min(count), dispatch_get_global_queue(class as isize, 0), (&raw mut step).cast(), work) };
    assert!(!step.has_failed.into_inner(), "A step of a model has failed");
}

#[cfg(test)]
pub(super) fn names_of_calm_threads() -> Vec<String> {
    let name = |(thread, _): &(pthread_t, _)| {
        let mut name = [0u8; 64];
        unsafe { libc::pthread_getname_np(*thread, name.as_mut_ptr().cast(), name.len()) };
        std::ffi::CStr::from_bytes_until_nul(&name).unwrap().to_string_lossy().into_owned()
    };
    known().threads.iter().map(name).collect()
}

#[cfg(test)]
pub mod tests {
    use super::super::{in_time, Backlog, Effort, PATIENCE};
    use super::*;
    use std::collections::BTreeSet;
    use std::sync::mpsc::channel;
    use std::time::{Duration, Instant};

    /// The priority that the scheduler works with. An override does not show in the class of a thread, but here.
    fn priority(thread: pthread_t) -> i32 {
        let mut info: libc::thread_extended_info = unsafe { std::mem::zeroed() };
        let mut count = libc::THREAD_EXTENDED_INFO_COUNT;
        let port = unsafe { libc::pthread_mach_thread_np(thread) };
        let result = unsafe { libc::thread_info(port, libc::THREAD_EXTENDED_INFO as _, (&raw mut info).cast(), &mut count) };
        assert_eq!(result, 0);
        info.pth_priority
    }

    /// Calm threads have 4, those of the app 31
    fn is_slow(thread: pthread_t) -> bool {
        priority(thread) < 20
    }

    /// Other tests need something too for a moment, and the computer can be busy
    fn eventually(is_so: impl Fn() -> bool) -> bool {
        let begun = Instant::now();
        while !is_so() {
            if begun.elapsed() > Duration::from_secs(20) {
                return false;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        true
    }

    fn becomes_slow(thread: pthread_t) -> bool {
        eventually(|| is_slow(thread))
    }

    fn this() -> pthread_t {
        unsafe { libc::pthread_self() }
    }

    /// What one test needs lifts the threads of all of them. So those that need something for a while run one after another.
    pub async fn alone() -> tokio::sync::MutexGuard<'static, ()> {
        static ALONE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
        ALONE.lock().await
    }

    /// Work for a calm thread that is over as soon as somebody waits for it, or false. Only in a test that is `alone`: what
    /// the others need is over sooner.
    pub fn is_lifted() -> bool {
        let begun = Instant::now();
        let mut fast = 0;
        while fast < 40 {
            if begun.elapsed() > Duration::from_secs(20) {
                return false;
            }
            std::thread::sleep(Duration::from_millis(5));
            fast = if is_slow(this()) { 0 } else { fast + 1 };
        }
        true
    }

    /// Of this thread, as it was asked for
    fn class() -> (u32, c_int) {
        let (mut class, mut below) = (CALM, 0);
        assert_eq!(unsafe { libc::pthread_get_qos_class_np(this(), &mut class, &mut below) }, 0);
        (class as u32, below)
    }

    /// A calm thread, and what ends it
    fn calm_thread() -> (pthread_t, impl FnOnce()) {
        let (tell, told) = channel();
        let (end, wait) = channel::<()>();
        let thread = std::thread::spawn(move || {
            Effort::Calm.run(|| {
                tell.send(this()).unwrap();
                let _ = wait.recv();
            });
        });
        let end = move || {
            drop(end);
            thread.join().unwrap();
        };
        (told.recv().unwrap(), end)
    }

    #[test]
    fn a_calm_thread_is_fast_for_as_long_as_somebody_waits() {
        let (before, end_before) = calm_thread();
        assert!(becomes_slow(before));
        let one = Lifted::new();
        assert!(!is_slow(before));
        // It begins while somebody waits
        let (meanwhile, end_meanwhile) = calm_thread();
        assert!(!is_slow(meanwhile));
        let two = Lifted::new();
        // By another thread than the one that has begun it
        std::thread::spawn(move || drop(one)).join().unwrap();
        assert!(!is_slow(before) && !is_slow(meanwhile));
        drop(two);
        assert!(becomes_slow(before) && becomes_slow(meanwhile));
        end_before();
        end_meanwhile();
        // Another test can have a new thread with the same number
        assert!(eventually(|| !known().threads.iter().any(|(thread, _)| [before, meanwhile].contains(thread))));
    }

    #[test]
    fn a_need_ends_with_a_panic_and_with_a_cancelled_task() {
        let (thread, end) = calm_thread();
        let panicked = catch_unwind(|| Effort::Fast.run(|| -> () { panic!("a test") }));
        assert!(panicked.is_err() && becomes_slow(thread));

        let runtime = tokio::runtime::Builder::new_current_thread().enable_time().build().unwrap();
        runtime.block_on(async {
            let endless = in_time(std::future::pending::<()>(), PATIENCE, || Backlog { waiting: 1, is_over: false });
            assert!(tokio::time::timeout(Duration::from_millis(20), endless).await.is_err());
        });
        assert!(becomes_slow(thread));
        end();
    }

    #[test]
    fn live_work_becomes_fast_in_the_middle() {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_time().build().unwrap();
        let _alone = runtime.block_on(alone());
        let (thread, end) = calm_thread();
        assert!(becomes_slow(thread));
        let waiting = AtomicUsize::new(0);
        let work = async {
            // Another phrase comes
            waiting.store(1, Ordering::Relaxed);
            // What other tests need is over sooner
            let mut fast = 0;
            while fast < 20 {
                tokio::time::sleep(Duration::from_millis(5)).await;
                fast = if is_slow(thread) { 0 } else { fast + 1 };
            }
        };
        let backlog = || Backlog { waiting: waiting.load(Ordering::Relaxed), is_over: false };
        runtime.block_on(async { tokio::time::timeout(Duration::from_secs(20), in_time(work, PATIENCE, backlog)).await.unwrap() });
        assert!(becomes_slow(thread));
        end();
    }

    #[test]
    fn a_thread_of_a_pool_is_as_it_was_before() {
        let runtime = tokio::runtime::Builder::new_current_thread().max_blocking_threads(1).build().unwrap();
        let state = || (this(), class());
        runtime.block_on(async {
            let before = tokio::task::spawn_blocking(state).await.unwrap();
            assert_ne!(before.1.0, CALM as u32);
            let calm = tokio::task::spawn_blocking(move || Effort::Calm.run(|| Effort::Calm.run(state))).await.unwrap();
            assert_eq!(calm, (before.0, (CALM as u32, 0)));
            assert_eq!(tokio::task::spawn_blocking(state).await.unwrap(), before);
            let panicked = tokio::task::spawn_blocking(|| Effort::Calm.run(|| -> () { panic!("a test") })).await;
            assert!(panicked.is_err());
            assert_eq!(tokio::task::spawn_blocking(state).await.unwrap(), before);
            assert!(!is_slow(before.0));
        });
    }

    /// The classes of the other threads that have helped with some short steps
    fn helpers() -> BTreeSet<u32> {
        let asks = this();
        let classes = Mutex::new(BTreeSet::new());
        in_parallel(4, 64, &|_| {
            let begun = Instant::now();
            while begun.elapsed() < Duration::from_micros(50) {}
            if this() != asks {
                classes.lock().unwrap().insert(class().0);
            }
        });
        classes.into_inner().unwrap()
    }

    #[test]
    fn steps_are_all_done_once() {
        for count in [0, 1, 3, 1000] {
            let done: Vec<AtomicUsize> = (0..count).map(|_| AtomicUsize::new(0)).collect();
            in_parallel(4, count, &|i| {
                done[i].fetch_add(1, Ordering::Relaxed);
            });
            assert!(done.iter().all(|done| done.load(Ordering::Relaxed) == 1));
        }
    }

    #[test]
    fn helpers_are_as_slow_as_the_thread_that_asks() {
        let are_fast = || {
            let classes = helpers();
            assert!(!classes.contains(&(CALM as u32)));
            classes.contains(&(FAST as u32))
        };
        assert!(eventually(are_fast));
        Effort::Calm.run(|| {
            assert!(eventually(|| helpers() == BTreeSet::from([CALM as u32])));
            assert!(eventually(|| {
                let _somebody_waits = Lifted::new();
                are_fast()
            }));
        });
    }

    #[test]
    fn a_step_that_panics_ends_the_work_with_a_panic() {
        for bad in [0, 63] {
            let fail = |i| {
                if i == bad {
                    // Like a panic, but without a message in the output of the tests
                    std::panic::resume_unwind(Box::new(()));
                }
            };
            assert!(catch_unwind(|| in_parallel(4, 64, &fail)).is_err());
        }
        let count = AtomicUsize::new(0);
        in_parallel(4, 64, &|_| {
            count.fetch_add(1, Ordering::Relaxed);
        });
        assert_eq!(count.into_inner(), 64);
    }
}
