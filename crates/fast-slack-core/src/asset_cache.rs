use lru::LruCache;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, SyncSender};
use std::sync::{Arc, Mutex, RwLock};
use std::thread::JoinHandle;
use std::time::{SystemTime, UNIX_EPOCH};

/// Default in-memory LRU byte ceiling (8 MiB — plenty for hundreds of 72px avatars & thumbnails).
pub const DEFAULT_MAX_MEM_BYTES: usize = 8 * 1024 * 1024;

/// Default on-disk asset cache ceiling (64 MiB).
pub const DEFAULT_MAX_DISK_BYTES: u64 = 64 * 1024 * 1024;

const DISK_QUEUE_CAPACITY: usize = 256;
const CACHE_FILE_EXT: &str = ".cache";

/// Snapshot of in-memory LRU cache usage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AssetCacheStats {
    pub mem_bytes: usize,
    pub mem_entries: usize,
}

struct MemState {
    lru: LruCache<String, Arc<[u8]>>,
    current_bytes: usize,
    disk_files: HashSet<String>,
    in_flight: HashMap<String, (u64, Arc<[u8]>)>,
}

enum DiskJob {
    Write {
        filename: String,
        generation: u64,
        bytes: Arc<[u8]>,
    },
    Touch {
        filename: String,
    },
    Remove {
        filename: String,
    },
    Flush(mpsc::Sender<()>),
    Shutdown,
}

struct DiskWorkerState {
    tx: SyncSender<DiskJob>,
    worker: Option<JoinHandle<()>>,
}

struct DiskHandle {
    dir: PathBuf,
    max_disk_bytes: u64,
    initial_disk_bytes: u64,
    mem: Arc<RwLock<MemState>>,
    state: Mutex<Option<DiskWorkerState>>,
}

impl DiskHandle {
    fn try_send(&self, job: DiskJob) -> Result<(), mpsc::TrySendError<DiskJob>> {
        let mut guard = match self.state.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        let worker = guard.get_or_insert_with(|| self.spawn_worker());
        worker.tx.try_send(job)
    }

    fn flush(&self) {
        let tx = {
            let guard = match self.state.lock() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            guard.as_ref().map(|w| w.tx.clone())
        };
        if let Some(tx) = tx {
            let (done_tx, done_rx) = mpsc::channel();
            if tx.send(DiskJob::Flush(done_tx)).is_ok() {
                let _ = done_rx.recv();
            }
        }
    }

    fn spawn_worker(&self) -> DiskWorkerState {
        let (tx, rx) = mpsc::sync_channel::<DiskJob>(DISK_QUEUE_CAPACITY);
        let worker_dir = self.dir.clone();
        let max_disk_bytes = self.max_disk_bytes;
        let initial_disk_bytes = self.initial_disk_bytes;
        let worker_mem = Arc::clone(&self.mem);
        let worker = std::thread::Builder::new()
            .name("fast-slack-asset-disk".into())
            .spawn(move || {
                run_disk_worker(
                    worker_dir,
                    max_disk_bytes,
                    initial_disk_bytes,
                    worker_mem,
                    rx,
                );
            })
            .ok();
        DiskWorkerState { tx, worker }
    }
}

impl Drop for DiskHandle {
    fn drop(&mut self) {
        let state = match self.state.lock() {
            Ok(mut g) => g.take(),
            Err(poisoned) => poisoned.into_inner().take(),
        };
        if let Some(mut st) = state {
            let _ = st.tx.send(DiskJob::Shutdown);
            if let Some(worker) = st.worker.take() {
                let _ = worker.join();
            }
        }
    }
}

/// Two-tier thread-safe asset cache (bounded in-memory byte LRU + bounded mtime disk cache).
///
/// Designed for GPUI's 120Hz render thread:
/// - [`Self::contains`] is an O(1) in-memory check with zero disk syscalls.
/// - [`Self::put`] enforces `max_mem_bytes` strictly and persists to disk asynchronously
///   on a dedicated background writer thread so UI frames never block on disk I/O.
/// - [`Self::get`] checks RAM first, falls back to in-flight/disk cache, and promotes hits
///   back into RAM without panicking.
pub struct BoundedAssetCache {
    mem: Arc<RwLock<MemState>>,
    max_mem_bytes: usize,
    disk: Option<DiskHandle>,
    next_generation: AtomicU64,
}

impl BoundedAssetCache {
    /// Default macOS disk cache directory: `~/Library/Caches/fast_slack/assets`.
    pub fn default_disk_cache_dir() -> PathBuf {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        home.join("Library")
            .join("Caches")
            .join("fast_slack")
            .join("assets")
    }

    /// Create a cache with the default 16 MiB RAM cap and 64 MiB disk cap in
    /// [`Self::default_disk_cache_dir`].
    pub fn new_default() -> Self {
        Self::with_limits(
            DEFAULT_MAX_MEM_BYTES,
            Some(Self::default_disk_cache_dir()),
            DEFAULT_MAX_DISK_BYTES,
        )
    }

    /// Create an in-memory-only bounded LRU cache (no disk persistence, no background thread).
    pub fn new_memory_only(max_mem_bytes: usize) -> Self {
        Self::with_limits(max_mem_bytes, None, 0)
    }

    /// Create a bounded cache with explicit RAM cap and optional disk cache directory + cap.
    pub fn with_limits(
        max_mem_bytes: usize,
        disk_dir: Option<PathBuf>,
        max_disk_bytes: u64,
    ) -> Self {
        let mut initial_disk_files = HashSet::new();
        let mut initial_disk_bytes = 0u64;

        let active_disk_dir = disk_dir.filter(|_| max_disk_bytes > 0).and_then(|dir| {
            if fs::create_dir_all(&dir).is_err() {
                return None;
            }
            if let Ok(entries) = fs::read_dir(&dir) {
                for entry in entries.flatten() {
                    let name = entry.file_name();
                    let Some(name_str) = name.to_str() else {
                        continue;
                    };
                    if !name_str.ends_with(CACHE_FILE_EXT) {
                        continue;
                    }
                    if let Ok(meta) = entry.metadata()
                        && meta.is_file()
                    {
                        initial_disk_bytes = initial_disk_bytes.saturating_add(meta.len());
                        initial_disk_files.insert(name_str.to_string());
                    }
                }
            }
            Some(dir)
        });

        let mem = Arc::new(RwLock::new(MemState {
            lru: LruCache::unbounded(),
            current_bytes: 0,
            disk_files: initial_disk_files,
            in_flight: HashMap::new(),
        }));

        let disk = active_disk_dir.map(|dir| {
            let handle = DiskHandle {
                dir,
                max_disk_bytes,
                initial_disk_bytes,
                mem: Arc::clone(&mem),
                state: Mutex::new(None),
            };
            // Only spawn the disk worker at startup if the cache already exceeds its disk cap;
            // otherwise spawn lazily on the first write/touch so idle sessions save an OS thread.
            if initial_disk_bytes > max_disk_bytes {
                let _ = handle.try_send(DiskJob::Flush(mpsc::channel().0));
            }
            handle
        });

        Self {
            mem,
            max_mem_bytes,
            disk,
            next_generation: AtomicU64::new(1),
        }
    }

    /// Configured in-memory byte cap.
    pub fn max_mem_bytes(&self) -> usize {
        self.max_mem_bytes
    }

    /// Configured on-disk byte cap (`0` if disk caching is disabled).
    pub fn max_disk_bytes(&self) -> u64 {
        self.disk.as_ref().map_or(0, |d| d.max_disk_bytes)
    }

    /// Fast O(1) presence check safe for the GPUI render thread (never performs disk I/O).
    pub fn contains(&self, key: &str) -> bool {
        let state = match self.mem.read() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        if state.lru.contains(key) {
            return true;
        }
        if self.disk.is_some() {
            let fname = disk_filename(key);
            if state.in_flight.contains_key(&fname) || state.disk_files.contains(&fname) {
                return true;
            }
        }
        false
    }

    /// Retrieve cached bytes by key, checking RAM LRU first and promoting from disk on miss.
    /// Never panics even on I/O errors or poisoned locks.
    pub fn get(&self, key: &str) -> Option<Arc<[u8]>> {
        let fname = self.disk.as_ref().map(|_| disk_filename(key));

        let mut should_read_disk = false;
        let mut promoted_from_inflight: Option<Arc<[u8]>> = None;

        {
            let mut state = match self.mem.write() {
                Ok(guard) => guard,
                Err(poisoned) => poisoned.into_inner(),
            };
            if let Some(hit) = state.lru.get(key) {
                return Some(Arc::clone(hit));
            }
            if let Some(ref fname) = fname {
                if let Some((_, pending)) = state.in_flight.get(fname) {
                    let cloned = Arc::clone(pending);
                    insert_into_mem(&mut state, self.max_mem_bytes, key.to_string(), Arc::clone(&cloned));
                    promoted_from_inflight = Some(cloned);
                } else if state.disk_files.contains(fname) {
                    should_read_disk = true;
                }
            }
        }

        if let Some(bytes) = promoted_from_inflight {
            return Some(bytes);
        }

        if !should_read_disk {
            return None;
        }

        let (disk, fname) = match (&self.disk, fname) {
            (Some(disk), Some(fname)) => (disk, fname),
            _ => return None,
        };

        let path = disk.dir.join(&fname);
        match fs::read(&path) {
            Ok(raw) => {
                let bytes: Arc<[u8]> = Arc::from(raw.into_boxed_slice());
                {
                    let mut state = match self.mem.write() {
                        Ok(guard) => guard,
                        Err(poisoned) => poisoned.into_inner(),
                    };
                    insert_into_mem(
                        &mut state,
                        self.max_mem_bytes,
                        key.to_string(),
                        Arc::clone(&bytes),
                    );
                }
                let _ = disk.try_send(DiskJob::Touch { filename: fname });
                Some(bytes)
            }
            Err(_) => {
                let mut state = match self.mem.write() {
                    Ok(guard) => guard,
                    Err(poisoned) => poisoned.into_inner(),
                };
                state.disk_files.remove(&fname);
                None
            }
        }
    }

    /// Insert bytes into the bounded RAM LRU (evicting oldest entries until within
    /// `max_mem_bytes`) and enqueue non-blocking disk persistence when enabled.
    pub fn put(&self, key: String, bytes: Vec<u8>) {
        let data: Arc<[u8]> = Arc::from(bytes.into_boxed_slice());
        let disk_info = self
            .disk
            .as_ref()
            .filter(|d| (data.len() as u64) <= d.max_disk_bytes)
            .map(|d| (d, disk_filename(&key)));

        let generation = self.next_generation.fetch_add(1, Ordering::Relaxed);

        {
            let mut state = match self.mem.write() {
                Ok(guard) => guard,
                Err(poisoned) => poisoned.into_inner(),
            };
            insert_into_mem(&mut state, self.max_mem_bytes, key, Arc::clone(&data));
            if let Some((_, ref fname)) = disk_info {
                state
                    .in_flight
                    .insert(fname.clone(), (generation, Arc::clone(&data)));
            }
        }

        if let Some((disk, fname)) = disk_info {
            let job = DiskJob::Write {
                filename: fname.clone(),
                generation,
                bytes: data,
            };
            if disk.try_send(job).is_err() {
                // Queue saturated or worker unavailable: roll back optimistic in-flight entry
                // so the UI thread never blocks and state remains consistent.
                let mut state = match self.mem.write() {
                    Ok(guard) => guard,
                    Err(poisoned) => poisoned.into_inner(),
                };
                if state
                    .in_flight
                    .get(&fname)
                    .is_some_and(|(g, _)| *g == generation)
                {
                    state.in_flight.remove(&fname);
                }
            }
        }
    }

    /// Remove a key from RAM and schedule deletion from disk cache.
    pub fn remove(&self, key: &str) -> bool {
        let fname = self.disk.as_ref().map(|_| disk_filename(key));
        let mut removed = false;
        {
            let mut state = match self.mem.write() {
                Ok(guard) => guard,
                Err(poisoned) => poisoned.into_inner(),
            };
            if let Some(old) = state.lru.pop(key) {
                state.current_bytes = state.current_bytes.saturating_sub(old.len());
                removed = true;
            }
            if let Some(ref fname) = fname {
                if state.in_flight.remove(fname).is_some() {
                    removed = true;
                }
                if state.disk_files.remove(fname) {
                    removed = true;
                }
            }
        }
        if let (Some(disk), Some(fname)) = (&self.disk, fname) {
            let _ = disk.try_send(DiskJob::Remove { filename: fname });
        }
        removed
    }

    /// Clear all in-memory entries (keeping disk cache intact).
    pub fn clear_memory(&self) {
        let mut state = match self.mem.write() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        state.lru.clear();
        state.current_bytes = 0;
    }

    /// Wait until all queued asynchronous disk writes and evictions have completed.
    pub fn flush_disk(&self) {
        if let Some(disk) = &self.disk {
            disk.flush();
        }
    }

    /// Return current in-memory byte usage and entry count.
    pub fn stats(&self) -> AssetCacheStats {
        let state = match self.mem.read() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        AssetCacheStats {
            mem_bytes: state.current_bytes,
            mem_entries: state.lru.len(),
        }
    }

    /// Number of known files currently indexed in the disk cache.
    pub fn disk_entry_count(&self) -> usize {
        let state = match self.mem.read() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        state.disk_files.len()
    }
}

fn insert_into_mem(state: &mut MemState, max_mem_bytes: usize, key: String, bytes: Arc<[u8]>) {
    if let Some(old) = state.lru.pop(&key) {
        state.current_bytes = state.current_bytes.saturating_sub(old.len());
    }
    let item_len = bytes.len();
    if item_len > max_mem_bytes {
        // Single item exceeds the total RAM cap; do not violate the memory ceiling.
        return;
    }
    while state.current_bytes.saturating_add(item_len) > max_mem_bytes {
        let Some((_, evicted)) = state.lru.pop_lru() else {
            break;
        };
        state.current_bytes = state.current_bytes.saturating_sub(evicted.len());
    }
    state.current_bytes = state.current_bytes.saturating_add(item_len);
    state.lru.put(key, bytes);
}

fn run_disk_worker(
    dir: PathBuf,
    max_disk_bytes: u64,
    mut total_bytes: u64,
    mem: Arc<RwLock<MemState>>,
    rx: mpsc::Receiver<DiskJob>,
) {
    if total_bytes > max_disk_bytes {
        total_bytes = enforce_disk_cap(&dir, max_disk_bytes, &mem);
    }

    let mut temp_seq = 0u64;
    while let Ok(job) = rx.recv() {
        match job {
            DiskJob::Write {
                filename,
                generation,
                bytes,
            } => {
                let target = dir.join(&filename);
                let prev_len = fs::metadata(&target).map(|m| m.len()).unwrap_or(0);
                temp_seq = temp_seq.wrapping_add(1);
                let tmp = dir.join(format!(".tmp-{}-{temp_seq}", std::process::id()));

                let wrote_ok = fs::write(&tmp, &bytes)
                    .and_then(|()| fs::rename(&tmp, &target))
                    .is_ok();

                if wrote_ok {
                    total_bytes = total_bytes
                        .saturating_sub(prev_len)
                        .saturating_add(bytes.len() as u64);
                    {
                        let mut state = match mem.write() {
                            Ok(guard) => guard,
                            Err(poisoned) => poisoned.into_inner(),
                        };
                        state.disk_files.insert(filename.clone());
                        if state
                            .in_flight
                            .get(&filename)
                            .is_some_and(|(g, _)| *g == generation)
                        {
                            state.in_flight.remove(&filename);
                        }
                    }
                    if total_bytes > max_disk_bytes {
                        total_bytes = enforce_disk_cap(&dir, max_disk_bytes, &mem);
                    }
                } else {
                    let _ = fs::remove_file(&tmp);
                    let mut state = match mem.write() {
                        Ok(guard) => guard,
                        Err(poisoned) => poisoned.into_inner(),
                    };
                    if state
                        .in_flight
                        .get(&filename)
                        .is_some_and(|(g, _)| *g == generation)
                    {
                        state.in_flight.remove(&filename);
                    }
                }
            }
            DiskJob::Touch { filename } => {
                let target = dir.join(&filename);
                if let Ok(file) = fs::OpenOptions::new().write(true).open(&target) {
                    let _ = file.set_modified(SystemTime::now());
                }
            }
            DiskJob::Remove { filename } => {
                let target = dir.join(&filename);
                if let Ok(meta) = fs::metadata(&target)
                    && fs::remove_file(&target).is_ok()
                {
                    total_bytes = total_bytes.saturating_sub(meta.len());
                }
            }
            DiskJob::Flush(done_tx) => {
                if total_bytes > max_disk_bytes {
                    total_bytes = enforce_disk_cap(&dir, max_disk_bytes, &mem);
                }
                let _ = done_tx.send(());
            }
            DiskJob::Shutdown => break,
        }
    }
}

fn enforce_disk_cap(dir: &Path, max_disk_bytes: u64, mem: &Arc<RwLock<MemState>>) -> u64 {
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };

    let mut files: Vec<(PathBuf, String, u64, SystemTime)> = Vec::new();
    let mut total_bytes = 0u64;

    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name_str) = name.to_str() else {
            continue;
        };
        if !name_str.ends_with(CACHE_FILE_EXT) {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let len = meta.len();
        let mtime = meta.modified().unwrap_or(UNIX_EPOCH);
        total_bytes = total_bytes.saturating_add(len);
        files.push((entry.path(), name_str.to_string(), len, mtime));
    }

    if total_bytes <= max_disk_bytes {
        return total_bytes;
    }

    // Oldest modification time first; tie-break deterministically by filename.
    files.sort_by(|a, b| a.3.cmp(&b.3).then_with(|| a.1.cmp(&b.1)));

    let mut evicted = Vec::new();
    for (path, fname, len, _) in files {
        if total_bytes <= max_disk_bytes {
            break;
        }
        if fs::remove_file(&path).is_ok() {
            total_bytes = total_bytes.saturating_sub(len);
            evicted.push(fname);
        }
    }

    if !evicted.is_empty() {
        let mut state = match mem.write() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        for fname in evicted {
            state.disk_files.remove(&fname);
        }
    }

    total_bytes
}

fn disk_filename(key: &str) -> String {
    format!("{}{CACHE_FILE_EXT}", sha256_hex(key.as_bytes()))
}

/// Deterministic FIPS 180-4 SHA-256 hex digest (pure Rust, zero extra dependencies)
/// used to derive collision-free, path-safe filenames for arbitrary asset keys.
fn sha256_hex(input: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];

    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];

    let bit_len = (input.len() as u64).wrapping_mul(8);
    let mut padded = Vec::with_capacity((input.len() + 9).div_ceil(64) * 64);
    padded.extend_from_slice(input);
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in padded.as_chunks::<64>().0 {
        let mut w = [0u32; 64];
        for (i, word) in chunk.as_chunks::<4>().0.iter().enumerate() {
            w[i] = u32::from_be_bytes(*word);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(64);
    for word in h {
        for byte in word.to_be_bytes() {
            out.push(HEX[(byte >> 4) as usize] as char);
            out.push(HEX[(byte & 0x0f) as usize] as char);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn temp_cache_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "fast_slack_asset_cache_{label}_{}_{nanos}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn sha256_matches_nist_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn memory_lru_enforces_exact_byte_cap_and_recency() {
        let cache = BoundedAssetCache::new_memory_only(100);
        cache.put("a".into(), vec![1u8; 40]);
        cache.put("b".into(), vec![2u8; 40]);
        assert_eq!(
            cache.stats(),
            AssetCacheStats {
                mem_bytes: 80,
                mem_entries: 2
            }
        );

        // Touch "a" so "b" becomes least recently used.
        assert_eq!(cache.get("a").as_deref(), Some(&[1u8; 40][..]));

        // Adding 40 bytes must evict "b", keeping "a" and "c" at 80 <= 100 bytes.
        cache.put("c".into(), vec![3u8; 40]);
        assert!(cache.contains("a"));
        assert!(!cache.contains("b"));
        assert!(cache.contains("c"));
        assert_eq!(cache.stats().mem_bytes, 80);
        assert_eq!(cache.stats().mem_entries, 2);

        // Overwriting an existing key updates byte count accurately.
        cache.put("c".into(), vec![4u8; 60]);
        assert_eq!(cache.stats().mem_bytes, 100);
        assert_eq!(cache.get("c").as_deref(), Some(&[4u8; 60][..]));

        // Oversized single entry (> max_mem_bytes) must never violate the memory cap.
        cache.put("huge".into(), vec![9u8; 150]);
        assert!(!cache.contains("huge"));
        assert!(cache.stats().mem_bytes <= 100);
    }

    #[test]
    fn default_8_mib_ram_cap_is_never_exceeded() {
        let cache = BoundedAssetCache::new_memory_only(DEFAULT_MAX_MEM_BYTES);
        // Insert 12 x 1 MiB blobs (12 MiB total) into an 8 MiB cap.
        for i in 0..12u8 {
            cache.put(format!("remote/thumb/{i}"), vec![i; 1024 * 1024]);
            assert!(cache.stats().mem_bytes <= DEFAULT_MAX_MEM_BYTES);
        }
        assert_eq!(cache.stats().mem_bytes, DEFAULT_MAX_MEM_BYTES);
        assert_eq!(cache.stats().mem_entries, 8);
        // Oldest 4 were evicted, newest 8 remain.
        assert!(!cache.contains("remote/thumb/0"));
        assert!(!cache.contains("remote/thumb/3"));
        assert!(cache.contains("remote/thumb/4"));
        assert!(cache.contains("remote/thumb/11"));
    }

    #[test]
    fn disk_cache_persists_promotes_and_evicts_oldest_mtime() {
        let dir = temp_cache_dir("disk_promote");

        {
            // Small 100-byte RAM cap, 250-byte disk cap.
            let cache = BoundedAssetCache::with_limits(100, Some(dir.clone()), 250);
            cache.put("remote/avatar/u1".into(), vec![10u8; 80]);
            cache.flush_disk();
            // Ensure distinct mtimes for deterministic eviction test.
            std::thread::sleep(Duration::from_millis(15));
            cache.put("remote/avatar/u2".into(), vec![20u8; 80]);
            cache.flush_disk();

            // u1 was evicted from RAM (80 + 80 > 100), but still known via disk index!
            assert_eq!(cache.stats().mem_bytes, 80);
            assert!(cache.contains("remote/avatar/u1"));
            assert!(cache.contains("remote/avatar/u2"));

            // Fetching u1 promotes it from disk back into RAM (evicting u2 from RAM).
            let u1 = cache.get("remote/avatar/u1").expect("promote u1 from disk");
            assert_eq!(u1.as_ref(), &[10u8; 80]);
            assert_eq!(cache.stats().mem_bytes, 80);

            // Adding two more 80-byte items pushes disk over 250 bytes (320 > 250),
            // forcing oldest-mtime eviction on disk down to <= 250 bytes (at most 3 files).
            std::thread::sleep(Duration::from_millis(15));
            cache.put("remote/avatar/u3".into(), vec![30u8; 80]);
            cache.flush_disk();
            std::thread::sleep(Duration::from_millis(15));
            cache.put("remote/avatar/u4".into(), vec![40u8; 80]);
            cache.flush_disk();

            let disk_total: u64 = fs::read_dir(&dir)
                .expect("read cache dir")
                .flatten()
                .filter_map(|e| e.metadata().ok().map(|m| m.len()))
                .sum();
            assert!(
                disk_total <= 250,
                "expected disk usage <= 250 bytes, got {disk_total}"
            );
            assert!(cache.disk_entry_count() <= 3);
            assert!(cache.contains("remote/avatar/u4"));
        }

        // Reopen a brand-new cache pointed at the same directory to verify cold startup index.
        let reopened = BoundedAssetCache::with_limits(100, Some(dir.clone()), 250);
        assert_eq!(reopened.stats().mem_entries, 0);
        assert!(reopened.contains("remote/avatar/u4"));
        let u4 = reopened
            .get("remote/avatar/u4")
            .expect("load u4 from disk after restart");
        assert_eq!(u4.as_ref(), &[40u8; 80]);
        assert_eq!(reopened.stats().mem_entries, 1);

        drop(reopened);
        let _ = fs::remove_dir_all(&dir);
    }
}
