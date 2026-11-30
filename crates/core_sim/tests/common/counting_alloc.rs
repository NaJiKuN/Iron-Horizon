#![allow(dead_code)]

use core::alloc::{GlobalAlloc, Layout};
use core::cell::Cell;
use std::alloc::System;
use std::sync::{Mutex, MutexGuard};

static ZERO_ALLOC_TEST_MUTEX: Mutex<()> = Mutex::new(());

thread_local! {
    static THREAD_SCOPE_DEPTH: Cell<u32> = const { Cell::new(0) };
    static THREAD_ALLOC_CALLS: Cell<u64> = const { Cell::new(0) };
    static THREAD_REALLOC_CALLS: Cell<u64> = const { Cell::new(0) };
}

pub struct CountingAllocator;

impl CountingAllocator {
    pub const fn new() -> Self {
        Self
    }

    pub fn reset(&self) {
        THREAD_ALLOC_CALLS.with(|c| c.set(0));
        THREAD_REALLOC_CALLS.with(|c| c.set(0));
        THREAD_SCOPE_DEPTH.with(|d| d.set(1));
    }

    pub fn begin_zero_alloc_scope(&self) {
        self.reset();
    }

    pub fn end_zero_alloc_scope(&self) -> (u64, u64) {
        THREAD_SCOPE_DEPTH.with(|d| d.set(0));
        (self.alloc_calls(), self.realloc_calls())
    }

    pub fn alloc_calls(&self) -> u64 {
        THREAD_ALLOC_CALLS.with(Cell::get)
    }

    pub fn realloc_calls(&self) -> u64 {
        THREAD_REALLOC_CALLS.with(Cell::get)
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
        let _ = THREAD_SCOPE_DEPTH.try_with(|depth| {
            if depth.get() > 0 {
                let _ = THREAD_ALLOC_CALLS.try_with(|c| c.set(c.get().saturating_add(1)));
            }
        });
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let _ = THREAD_SCOPE_DEPTH.try_with(|depth| {
            if depth.get() > 0 {
                let _ = THREAD_REALLOC_CALLS.try_with(|c| c.set(c.get().saturating_add(1)));
            }
        });
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}
