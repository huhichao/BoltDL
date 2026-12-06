/// Reclaims unused heap memory and trims OS working set pages back to the kernel.
///
/// Zero external C dependencies — invokes only system-provided allocators / kernel APIs.
/// On Windows, callers must release heavy GDI/HWND/heap buffers *before* invoking this so
/// working-set trimming actually frees real physical pages instead of triggering immediate faults.
pub fn reclaim_process_memory() {
    #[cfg(target_os = "macos")]
    unsafe {
        unsafe extern "C" {
            fn malloc_zone_pressure_relief(zone: *mut core::ffi::c_void, goal: usize) -> usize;
        }
        let _ = malloc_zone_pressure_relief(core::ptr::null_mut(), 0);
    }

    #[cfg(target_os = "windows")]
    unsafe {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetProcessHeap() -> *mut core::ffi::c_void;
            fn HeapCompact(h_heap: *mut core::ffi::c_void, dw_flags: u32) -> usize;
            fn GetCurrentProcess() -> *mut core::ffi::c_void;
            fn K32EmptyWorkingSet(h_process: *mut core::ffi::c_void) -> i32;
        }
        let heap = GetProcessHeap();
        if !heap.is_null() {
            let _ = HeapCompact(heap, 0);
        }
        let _ = K32EmptyWorkingSet(GetCurrentProcess());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_reclaim_process_memory_smoke() {
        let mut scratch = vec![42u8; 2 * 1024 * 1024];
        std::hint::black_box(&mut scratch);
        drop(scratch);
        reclaim_process_memory();
    }
}
