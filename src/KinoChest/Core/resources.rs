//! Per-operation limits, including the worker already doing the job.
//! Sample on a background thread, outside per-file loops.
use crate::Core::scanner::unescape_octal;
use std::cell::Cell;
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

pub(crate) const MAX_WORKERS: usize = 8;

// Count running jobs, never queued work or idle threads. A coordinator which
// asks for helpers is already part of its own limit. Nested operations on
// that same thread do not represent another competing job.
static ACTIVE: AtomicUsize = AtomicUsize::new(0);

// The same for the jobs that read the folders of a library, with a count of all there have been.
static READING: AtomicUsize = AtomicUsize::new(0);
static READS: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    static DEPTH: Cell<usize> = const { Cell::new(0) };
    static SAMPLED: Cell<Option<Instant>> = const { Cell::new(None) };
}

#[must_use]
pub(crate) struct Activity {
    reads_library: bool,
    // The thread which registered the job must release it, including on unwind.
    _local: std::marker::PhantomData<std::rc::Rc<()>>,
}

pub(crate) fn activity() -> Activity {
    begin(false)
}

/// For a job that may read the folders of a library.
pub(crate) fn library_activity() -> Activity {
    begin(true)
}

fn begin(reads_library: bool) -> Activity {
    let depth = DEPTH.get();
    DEPTH.set(depth + 1);
    if depth == 0 {
        ACTIVE.fetch_add(1, Ordering::Relaxed);
    }
    if reads_library {
        READING.fetch_add(1, Ordering::Relaxed);
        READS.fetch_add(1, Ordering::Relaxed);
    }
    Activity {
        reads_library,
        _local: std::marker::PhantomData,
    }
}

impl Drop for Activity {
    fn drop(&mut self) {
        if self.reads_library {
            READING.fetch_sub(1, Ordering::Relaxed);
        }
        let remaining = DEPTH.get() - 1;
        DEPTH.set(remaining);
        if remaining == 0 {
            ACTIVE.fetch_sub(1, Ordering::Relaxed);
        }
    }
}

/// How many jobs have read a library's folders, or `None` while one does. The same number twice
/// means that none has in between.
pub(crate) fn library_reads() -> Option<usize> {
    (READING.load(Ordering::Relaxed) == 0).then(|| READS.load(Ordering::Relaxed))
}

fn fair_share(limit: usize, active: usize, own: usize) -> usize {
    limit.saturating_sub(active.saturating_sub(own)).max(1)
}

/// Total helper slots after allowing for the caller and unrelated work.
/// The reservation itself checks concurrent grants atomically.
pub(crate) fn helper_capacity() -> usize {
    // A long import or save can span many batches. Keep /proc off the UI thread.
    let active = DEPTH.get() != 0;
    let limit = if active { recent_limit() } else { last_limit() };
    fair_share(limit, ACTIVE.load(Ordering::Relaxed), usize::from(active)).min(MAX_WORKERS) - 1
}

/// A preflight hint for callers that can skip allocating a parallel batch.
pub(crate) fn local_limit() -> usize {
    1 + helper_capacity().saturating_sub(crate::Core::parallel::reserved_helpers())
}

/// Keep the sampling clock across successive batches on the same thread,
/// even when the previous reading allowed only the caller to work.
pub(crate) fn recent_limit() -> usize {
    if SAMPLED
        .get()
        .is_none_or(|at| at.elapsed() >= Duration::from_secs(2))
    {
        worker_limit()
    } else {
        last_limit()
    }
}

// Exclude a queue's own active jobs before deducting helpers. Even helpers
// borrowed by those jobs use additional slots. Each queue enforces its own
// minimum so a slow disk or provider cannot block every other action.
fn available(limit: usize, active: usize, own: usize, helpers: usize) -> usize {
    fair_share(limit, active, own)
        .saturating_sub(helpers)
        .max(1)
}

pub(crate) fn queue_limit(limit: usize, own: usize) -> usize {
    available(
        limit,
        ACTIVE.load(Ordering::Relaxed),
        own,
        crate::Core::parallel::reserved_helpers(),
    )
}

/// When every permitted worker could be blocked, leave one thread asleep
/// to check for spare capacity. Only create it for real queued work, within
/// the existing ceiling. It has no activity guard until it takes a job.
pub(crate) fn queue_threads(demand: usize, limit: usize, ceiling: usize) -> usize {
    demand.min(limit.saturating_add(1)).min(ceiling)
}

fn budget(cpus: usize, available_mib: Option<u64>) -> usize {
    // Leave a processor for the interface and other applications where possible.
    // Allow headroom for image decoding and resizing, even when several workers
    // need their largest buffers together. This is a ceiling, not a reservation.
    let cpu_limit = if cpus > 2 { cpus - 1 } else { cpus };
    let memory_limit = available_mib.map_or(4, |mib| (mib / 256).min(MAX_WORKERS as u64) as usize);
    cpu_limit.min(memory_limit).max(1)
}

pub(crate) fn worker_limit() -> usize {
    let cpus = std::thread::available_parallelism().map_or(1, usize::from);
    let limit = budget(cpus, available_mib());
    SAMPLED.set(Some(Instant::now()));
    LAST_LIMIT.store(limit, Ordering::Relaxed);
    limit
}

// Drive characteristics remain the ceiling over a long operation. The
// current processor and memory limit is applied again at every lease.
pub(crate) fn io_limit(path: &Path) -> usize {
    worker_limit();
    drive_limit(path)
}

fn available_mib() -> Option<u64> {
    memory_from(&fs::read_to_string("/proc/meminfo").ok()?)
}

fn memory_from(info: &str) -> Option<u64> {
    let mut row = info
        .lines()
        .find_map(|s| s.strip_prefix("MemAvailable:"))?
        .split_whitespace();
    let kib = row.next()?.parse::<u64>().ok()?;
    (row.next()? == "kB").then_some(kib / 1024)
}

fn drive_limit(path: &Path) -> usize {
    let Ok(table) = fs::read_to_string("/proc/self/mounts") else {
        return MAX_WORKERS;
    };
    let path = path.canonicalize().unwrap_or_else(|_| path.to_owned());
    match mount(&path, &table) {
        Some((device, _)) if removable(device) => 2,
        Some((_, kind)) => kind_limit(kind),
        None => MAX_WORKERS,
    }
}

/// The device and the kind of the filesystem that holds `path`, from the kernel's mount list. A
/// nested local mount below a share (or vice versa) takes precedence.
fn mount<'a>(path: &Path, table: &'a str) -> Option<(&'a str, &'a str)> {
    let mut depth = 0;
    let mut found = None;
    for row in table.lines() {
        let mut fields = row.split_ascii_whitespace();
        let (Some(device), Some(point), Some(kind)) = (fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        let point = unescape_octal(point);
        if point.len() >= depth && path.starts_with(&point) {
            depth = point.len();
            found = Some((device, kind));
        }
    }
    found
}

/// Network shares, and what a program shows as a filesystem, can take a long time for each file.
fn kind_limit(kind: &str) -> usize {
    match kind {
        "iso9660" | "udf" => 1,
        "cifs" | "smb3" | "nfs" | "nfs4" | "9p" | "ceph" | "afs" | "fuse" => 2,
        // Several local drives as one.
        "fuse.mergerfs" => MAX_WORKERS,
        _ if kind.starts_with("fuse.") => 2,
        _ => MAX_WORKERS,
    }
}

/// A USB stick or a memory card, by what the kernel knows of `/dev/sdb1`, or of the whole
/// `/dev/sdb`.
fn removable(device: &str) -> bool {
    let Ok(meta) = fs::metadata(device) else {
        return false;
    };
    if !device.starts_with("/dev/") {
        return false;
    }
    let number = meta.rdev();
    let known = PathBuf::from(format!(
        "/sys/dev/block/{}:{}",
        libc::major(number),
        libc::minor(number)
    ));
    ["removable", "../removable"]
        .iter()
        .find_map(|name| fs::read_to_string(known.join(name)).ok())
        .is_some_and(|answer| answer.trim() == "1")
}

// Background jobs refresh this hint. A synchronous view projection never waits
// for a filesystem probe or a network drive. Until the first sample, work inline.
static LAST_LIMIT: AtomicUsize = AtomicUsize::new(1);

pub(crate) fn last_limit() -> usize {
    LAST_LIMIT.load(Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn consecutive_io_batches_refresh_a_stale_sample_on_the_same_thread() {
        let old = Instant::now() - Duration::from_secs(5);
        SAMPLED.set(Some(old));
        assert!((1..=MAX_WORKERS).contains(&recent_limit()));
        let sampled = SAMPLED.get().unwrap();
        assert!(sampled > old);
        recent_limit();
        assert_eq!(SAMPLED.get(), Some(sampled));
    }

    #[test]
    fn overlapping_queues_do_not_charge_their_own_workers_twice() {
        assert_eq!(fair_share(8, 4, 1), 5);
        assert_eq!(fair_share(8, 4, 0), 4);
        assert_eq!(fair_share(8, 4, 4), 8);
        assert_eq!(fair_share(2, 20, 1), 1);
        assert_eq!(fair_share(1, 0, 2), 1);
        assert_eq!(fair_share(4, 0, 1), 4);
    }

    #[test]
    fn queues_count_helpers_even_if_their_own_caller_borrowed_them() {
        // One scan with seven helpers, then the same scan releasing them.
        assert_eq!(available(8, 1, 0, 7), 1);
        assert_eq!(available(8, 1, 0, 0), 7);
        // Two jobs from this queue, one unrelated job and three helpers.
        assert_eq!(available(8, 3, 2, 3), 4);
        assert_eq!(available(8, 2, 2, 3), 5);
        assert_eq!(available(2, 3, 2, 7), 1);
        assert_eq!(available(8, 0, 0, 0), 8);
    }

    #[test]
    fn only_a_backlog_needs_a_waiting_thread_and_settings_stay_serial() {
        for demand in 0..=24 {
            assert_eq!(queue_threads(demand, 2, 8), demand.min(3));
            assert_eq!(queue_threads(demand, 8, 8), demand.min(8));
            assert_eq!(queue_threads(demand, 1, 1), demand.min(1));
        }
    }

    #[test]
    fn nested_job_accounting_survives_unwind_and_early_release() {
        assert_eq!(DEPTH.get(), 0);
        let outer = activity();
        let inner = activity();
        drop(outer);
        assert_eq!(DEPTH.get(), 1);
        let result = std::panic::catch_unwind(|| {
            let _work = activity();
            panic!("cancel test job");
        });
        assert!(result.is_err());
        assert_eq!(DEPTH.get(), 1);
        drop(inner);
        assert_eq!(DEPTH.get(), 0);
    }

    #[test]
    fn only_jobs_that_read_a_library_count_as_its_use() {
        // Other tests can read one at the same time, so only what this one does is certain.
        let before = READS.load(Ordering::Relaxed);
        let reading = library_activity();
        assert_eq!(library_reads(), None);
        assert!(READS.load(Ordering::Relaxed) > before);
        drop(activity());
        assert_eq!(library_reads(), None);
        drop(reading);
        assert_eq!(DEPTH.get(), 0);
    }

    #[test]
    fn work_caps_follow_processor_availability_and_memory_pressure() {
        for (cpus, limit) in [(0, 1), (1, 1), (2, 2), (3, 2), (6, 5), (128, 8)] {
            assert_eq!(budget(cpus, Some(u64::MAX)), limit);
        }
        for (mib, limit) in [(0, 1), (511, 1), (512, 2), (1024, 4), (2048, 8)] {
            assert_eq!(budget(32, Some(mib)), limit);
        }
        assert_eq!(budget(32, None), 4);
        assert_eq!(budget(1, None), 1);
        assert!((1..=MAX_WORKERS).contains(&worker_limit()));
        assert!((1..=MAX_WORKERS).contains(&io_limit(Path::new("."))));
    }

    #[test]
    fn memory_probe_uses_available_pages_and_accepts_only_known_units() {
        assert_eq!(
            memory_from("MemFree: 0 kB\nMemAvailable:   524288 kB"),
            Some(512)
        );
        assert_eq!(memory_from("MemAvailable: 1000 MB"), None);
        assert_eq!(memory_from("MemAvailable: n/a kB"), None);
        assert_eq!(memory_from("MemFree: 10 kB"), None);
    }

    #[test]
    fn mount_cap_respects_component_boundaries_escapes_and_nested_mounts() {
        let table = "disk /Media/TV ext4 rw\nshare /Media nfs4 rw\nx /My\\040Videos cifs rw\ny /DVD udf ro\n\
            gvfsd-fuse /run/user/1000/gvfs fuse.gvfsd-fuse rw\na:b /pool fuse.mergerfs rw\ndisk / ext4 rw";
        for (path, cap) in [
            ("/Media", 2),
            ("/Media/TV/a", 8),
            ("/Media/TV2", 2),
            ("/Media2", 8),
            ("/My Videos", 2),
            ("/DVD", 1),
            ("/run/user/1000/gvfs/smb-share:server=nas,share=films", 2),
            ("/pool/Films", 8),
        ] {
            let (_, kind) = mount(Path::new(path), table).unwrap();
            assert_eq!(kind_limit(kind), cap, "{path}");
        }
        assert_eq!(mount(Path::new("/x"), "nothing here"), None);
    }
}
