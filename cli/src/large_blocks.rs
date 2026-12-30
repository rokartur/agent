use std::alloc::{GlobalAlloc, Layout, System};

/// Maps large blocks straight from the kernel, so freeing one gives its memory back. macOS malloc keeps them dirty instead:
/// a few turns with images left a session at 400 MB of freed request bodies, for as long as it ran.
pub struct LargeBlocks;

const LARGE: usize = 256 * 1024;
/// The page size of an Intel Mac, the smallest there is: mmap gives at least this alignment.
const PAGE: usize = 4096;

fn is_large(layout: Layout) -> bool {
    layout.size() >= LARGE && layout.align() <= PAGE
}

// SAFETY: `is_large` depends on the layout alone, and a block is always freed with the layout it was allocated with, so
// what mmap gave goes to munmap and the rest to `System`.
unsafe impl GlobalAlloc for LargeBlocks {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if !is_large(layout) {
            return unsafe { System.alloc(layout) };
        }
        let block = unsafe { libc::mmap(std::ptr::null_mut(), layout.size(), libc::PROT_READ | libc::PROT_WRITE, libc::MAP_ANON | libc::MAP_PRIVATE, -1, 0) };
        if block == libc::MAP_FAILED { std::ptr::null_mut() } else { block.cast() }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        // Fresh pages are zero already.
        if is_large(layout) { unsafe { self.alloc(layout) } } else { unsafe { System.alloc_zeroed(layout) } }
    }

    unsafe fn dealloc(&self, block: *mut u8, layout: Layout) {
        if is_large(layout) {
            unsafe { libc::munmap(block.cast(), layout.size()) };
        } else {
            unsafe { System.dealloc(block, layout) };
        }
    }

    unsafe fn realloc(&self, block: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        let resized = unsafe { Layout::from_size_align_unchecked(size, layout.align()) };
        if !is_large(layout) && !is_large(resized) {
            return unsafe { System.realloc(block, layout, size) };
        }
        let new = unsafe { self.alloc(resized) };
        if !new.is_null() {
            unsafe {
                std::ptr::copy_nonoverlapping(block, new, layout.size().min(size));
                self.dealloc(block, layout);
            }
        }
        new
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    const SIZES: [usize; 8] = [1, 4096, LARGE - 1, LARGE, LARGE + 1, LARGE + 16384, 2 * LARGE, (1 << 20) + 5];

    fn footprint() -> u64 {
        let mut usage = std::mem::MaybeUninit::<libc::rusage_info_v4>::zeroed();
        // SAFETY: the buffer is a rusage_info_v4, as the flavor asks.
        let failed = unsafe { libc::proc_pid_rusage(std::process::id() as i32, libc::RUSAGE_INFO_V4, usage.as_mut_ptr().cast()) };
        assert_eq!(failed, 0);
        unsafe { usage.assume_init() }.ri_phys_footprint
    }

    fn filled(layout: Layout, byte: u8) -> *mut u8 {
        let block = unsafe { LargeBlocks.alloc(layout) };
        assert!(!block.is_null());
        assert_eq!(block as usize % layout.align(), 0, "{layout:?}");
        unsafe { block.write_bytes(byte, layout.size()) };
        block
    }

    fn holds(block: *const u8, size: usize, byte: u8) -> bool {
        let held = unsafe { std::slice::from_raw_parts(block, size) };
        // Compared as a whole: a loop over the bytes takes seconds in a debug build.
        held == vec![byte; size]
    }

    #[test]
    fn freed_large_blocks_leave_the_process() {
        let before = footprint();
        let blocks: Vec<Vec<u8>> = (0..300).map(|_| vec![1; (1 << 20) + 1]).collect();
        let held = footprint();
        drop(blocks);
        let after = footprint();
        assert!(held > before + (250 << 20), "{before} {held}");
        // Other tests allocate at the same time.
        assert!(after < before + (100 << 20), "{} MB of 300 stayed", (after - before) >> 20);
    }

    #[test]
    fn a_block_keeps_its_alignment_and_its_bytes_through_every_resize() {
        for align in [1, 4096, 16384, 1 << 20] {
            for old in SIZES {
                for new in SIZES {
                    let layout = Layout::from_size_align(old, align).unwrap();
                    let block = unsafe { LargeBlocks.realloc(filled(layout, 7), layout, new) };
                    assert!(!block.is_null());
                    assert_eq!(block as usize % align, 0, "{old} to {new} aligned to {align}");
                    assert!(holds(block, old.min(new), 7), "{old} to {new} aligned to {align}");
                    unsafe {
                        block.write_bytes(9, new);
                        LargeBlocks.dealloc(block, Layout::from_size_align(new, align).unwrap());
                    }
                }
            }
        }
    }

    #[test]
    fn a_zeroed_block_is_zero_where_a_dirty_one_was_freed() {
        for align in [1, 4096, 32768] {
            for size in SIZES {
                let layout = Layout::from_size_align(size, align).unwrap();
                unsafe { LargeBlocks.dealloc(filled(layout, 0xff), layout) };
                let block = unsafe { LargeBlocks.alloc_zeroed(layout) };
                assert!(holds(block, size, 0), "{layout:?}");
                unsafe { LargeBlocks.dealloc(block, layout) };
            }
        }
    }

    #[test]
    fn a_block_too_large_for_memory_is_null_and_a_failed_resize_keeps_the_old_one() {
        let huge = Layout::from_size_align(isize::MAX as usize, 1).unwrap();
        assert!(unsafe { LargeBlocks.alloc(huge) }.is_null());
        assert!(unsafe { LargeBlocks.alloc_zeroed(huge) }.is_null());
        for size in [100, LARGE] {
            let layout = Layout::from_size_align(size, 1).unwrap();
            let block = filled(layout, 7);
            assert!(unsafe { LargeBlocks.realloc(block, layout, huge.size()) }.is_null());
            assert!(holds(block, size, 7));
            unsafe { LargeBlocks.dealloc(block, layout) };
        }
        assert!(Vec::<u8>::new().try_reserve(isize::MAX as usize).is_err());
    }

    #[test]
    fn many_threads_resize_blocks_and_free_the_ones_of_others() {
        let (senders, receivers): (Vec<_>, Vec<_>) = (0..16).map(|_| mpsc::channel::<Vec<u8>>()).unzip();
        std::thread::scope(|scope| {
            for (thread, received) in receivers.into_iter().enumerate() {
                let next = senders[(thread + 1) % senders.len()].clone();
                scope.spawn(move || {
                    let mut random = thread as u64 + 1;
                    for round in 0..100 {
                        random = random.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                        let size = (random >> 33) as usize % (4 * LARGE) + 1;
                        let byte = round as u8;
                        let mut block = vec![byte; size];
                        block.resize(size * 2, byte);
                        block.truncate(size / 2 + 1);
                        block.shrink_to_fit();
                        assert!(holds(block.as_ptr(), block.len(), byte));
                        let _ = next.send(block);
                        for block in received.try_iter() {
                            assert!(holds(block.as_ptr(), block.len(), block[0]));
                        }
                    }
                });
            }
        });
    }
}
