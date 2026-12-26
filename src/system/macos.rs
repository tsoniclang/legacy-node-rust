use std::{
    ffi::{CStr, c_void},
    io,
    mem::MaybeUninit,
};
unsafe extern "C" {
    static mach_task_self_: u32;
    fn mach_host_self() -> u32;
    fn mach_thread_self() -> u32;
    fn mach_port_deallocate(task: u32, name: u32) -> i32;
    fn malloc_zone_statistics(zone: *mut c_void, stats: *mut usize);
}
fn wall() -> f64 {
    crate::process::clock(libc::CLOCK_REALTIME).as_secs_f64()
}
pub fn processAge() -> io::Result<f64> {
    let mut info = MaybeUninit::<libc::proc_bsdinfo>::uninit();
    let n = size_of::<libc::proc_bsdinfo>() as i32;
    // SAFETY: flavor and requested record agree and the size is checked before reading.
    unsafe {
        if libc::proc_pidinfo(
            libc::getpid(),
            libc::PROC_PIDTBSDINFO,
            0,
            info.as_mut_ptr().cast(),
            n,
        ) != n
        {
            return Err(io::Error::last_os_error());
        }
        let b = info.assume_init();
        Ok((wall() - b.pbi_start_tvsec as f64 - b.pbi_start_tvusec as f64 / 1e6).max(0.))
    }
}
pub fn memoryNumbers() -> io::Result<[i64; 5]> {
    let mut info = MaybeUninit::<libc::proc_taskinfo>::uninit();
    let n = size_of::<libc::proc_taskinfo>() as i32;
    let mut stats = [0usize; 4];
    // SAFETY: correct proc_taskinfo flavor and byte length. Darwin malloc_statistics_t occupies four machine words on arm64.
    unsafe {
        if libc::proc_pidinfo(
            libc::getpid(),
            libc::PROC_PIDTASKINFO,
            0,
            info.as_mut_ptr().cast(),
            n,
        ) != n
        {
            return Err(io::Error::last_os_error());
        }
        libc_zone(&mut stats);
        Ok([
            info.assume_init().pti_resident_size as i64,
            stats[3] as i64,
            stats[1] as i64,
            0,
            0,
        ])
    }
}
fn libc_zone(stats: &mut [usize; 4]) {
    // SAFETY: a null zone requests the aggregate, stats is four aligned words.
    unsafe { malloc_zone_statistics(std::ptr::null_mut(), stats.as_mut_ptr()) }
}
pub fn thread_cpu() -> io::Result<[i64; 2]> {
    let mut b = MaybeUninit::<libc::thread_basic_info>::uninit();
    let mut count = (size_of::<libc::thread_basic_info>() / 4) as u32;
    // SAFETY: the flavor selects thread_basic_info. Release the acquired send right on both paths.
    unsafe {
        let thread = mach_thread_self();
        let rc = libc::thread_info(
            thread,
            libc::THREAD_BASIC_INFO as _,
            b.as_mut_ptr().cast(),
            &mut count,
        );
        mach_port_deallocate(mach_task_self_, thread);
        if rc != 0 {
            return Err(io::Error::other("thread_info failed"));
        }
        let t = b.assume_init();
        Ok(
            [t.user_time, t.system_time]
                .map(|v| v.seconds as i64 * 1000000 + v.microseconds as i64),
        )
    }
}
fn query(key: &CStr, out: &mut [u8]) -> io::Result<usize> {
    let mut n = out.len();
    // SAFETY: key is terminated and the writable length is supplied in bytes.
    if unsafe {
        libc::sysctlbyname(
            key.as_ptr(),
            out.as_mut_ptr().cast(),
            &mut n,
            std::ptr::null_mut(),
            0,
        )
    } != 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(n)
}
pub fn systemUptime() -> f64 {
    let mut t = [0; 16];
    if query(c"kern.boottime", &mut t).unwrap_or(0) < 8 {
        return 0.0;
    }
    // Darwin libuv subtracts the two whole-second fields independently.
    let now = crate::process::clock(libc::CLOCK_REALTIME).as_secs() as i64;
    let boot = i64::from_ne_bytes(t[..8].try_into().unwrap());
    (now - boot) as f64
}
pub fn totalMemory() -> io::Result<i64> {
    let mut n = [0; 8];
    query(c"hw.memsize", &mut n)?;
    Ok(i64::from_ne_bytes(n))
}
pub fn freeMemory() -> io::Result<i64> {
    page_bytes(false)
}
pub fn availableBytes() -> io::Result<i64> {
    page_bytes(true)
}
fn page_bytes(reclaimable: bool) -> io::Result<i64> {
    let mut info = MaybeUninit::<libc::vm_statistics>::uninit();
    let mut n = (size_of::<libc::vm_statistics>() / 4) as u32;
    // SAFETY: HOST_VM_INFO initializes vm_statistics. Release the host port before returning.
    unsafe {
        let host = mach_host_self();
        let rc = libc::host_statistics(host, libc::HOST_VM_INFO, info.as_mut_ptr().cast(), &mut n);
        mach_port_deallocate(mach_task_self_, host);
        if rc != 0 {
            return Err(io::Error::other("host_statistics failed"));
        }
        let vm = info.assume_init();
        let mut pages = i64::from(vm.free_count);
        if reclaimable {
            pages += i64::from(vm.inactive_count) + i64::from(vm.purgeable_count);
        }
        Ok(pages * libc::sysconf(libc::_SC_PAGESIZE))
    }
}
pub fn cpuSnapshot(
    models: &mut Vec<tsonic_runtime::Text>,
    speeds: &mut Vec<u32>,
    times: &mut Vec<f64>,
) -> io::Result<()> {
    let mut label = [0; 256];
    let n = query(c"machdep.cpu.brand_string", &mut label)?;
    let name = String::from_utf8_lossy(&label[..n])
        .trim_end_matches('\0')
        .to_owned();
    let mut speed = [0; 8];
    let _ = query(c"hw.cpufrequency", &mut speed);
    let mhz = (u64::from_ne_bytes(speed) / 1000000) as u32;
    let (mut cpus, mut len, mut ptr) = (0, 0, std::ptr::null_mut());
    // SAFETY: on success the kernel owns len integer ticks in the returned region until vm_deallocate.
    unsafe {
        let host = mach_host_self();
        let rc = libc::host_processor_info(
            host,
            libc::PROCESSOR_CPU_LOAD_INFO,
            &mut cpus,
            &mut ptr,
            &mut len,
        );
        mach_port_deallocate(mach_task_self_, host);
        if rc != 0 || ptr.is_null() {
            return Err(io::Error::other("host_processor_info failed"));
        }
        let scale = 1000. / libc::sysconf(libc::_SC_CLK_TCK) as f64;
        for v in std::slice::from_raw_parts(ptr, len as usize).chunks_exact(4) {
            models.push(name.as_str().into());
            speeds.push(mhz);
            times.extend([v[0], v[3], v[1], v[2], 0].map(|x| x as u32 as f64 * scale))
        }
        libc::vm_deallocate(mach_task_self_, ptr as _, len as usize * 4);
    }
    Ok(())
}
