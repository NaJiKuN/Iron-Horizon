#![allow(dead_code)]

use core::alloc::{GlobalAlloc, Layout};
use core::sync::atomic::{AtomicU64, Ordering};
use std::alloc::System;
use std::sync::{Mutex, MutexGuard};

static ZERO_ALLOC_TEST_MUTEX: Mutex<()> = Mutex::new(());

pub struct CountingAllocator {
    alloc_calls: AtomicU64,
    realloc_calls: AtomicU64,
}

impl CountingAllocator {
    pub const fn new() -> Self {
        Self {
            alloc_calls: AtomicU64::new(0),
            realloc_calls: AtomicU64::new(0),
        }
    }

    pub fn reset(&self) {
        self.alloc_calls.store(0, Ordering::SeqCst);
        self.realloc_calls.store(0, Ordering::SeqCst);
    }

    pub fn alloc_calls(&self) -> u64 {
        self.alloc_calls.load(Ordering::SeqCst)
    }

    pub fn realloc_calls(&self) -> u64 {
        self.realloc_calls.load(Ordering::SeqCst)
    }

    pub fn total_alloc_ops(&self) -> u64 {
        self.alloc_calls() + self.realloc_calls()
    }

    pub fn lock_test_window(&self) -> MutexGuard<'static, ()> {
        ZERO_ALLOC_TEST_MUTEX
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

impl Default for CountingAllocator {
    fn default() -> Self {
        Self::new()
    }
}

unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        self.alloc_calls.fetch_add(1, Ordering::Relaxed);
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        self.realloc_calls.fetch_add(1, Ordering::Relaxed);
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}
