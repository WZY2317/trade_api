#![deny(unused_crate_dependencies)]
pub mod agent;
pub mod dns_resolver;
pub mod error;
//pub mod logger;
pub mod rustls_init;
pub mod serde_aux;
pub mod spdlogger;
pub use error::Error;
pub use rustls_init::init_rustls;
pub use spdlogger::init_async_logger;
pub use spdlogger::init_logger;

pub fn time() -> u64 {
    unsafe { libc::time(std::ptr::null_mut()) as u64 }
}

pub fn time_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
}

#[allow(dead_code)]
pub fn time_us() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_micros()
}

pub fn time_ns() -> i64 {
    let mut timespec = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    unsafe {
        libc::clock_gettime(libc::CLOCK_REALTIME, &mut timespec);
    }

    timespec.tv_sec * 1_000_000_000 + timespec.tv_nsec
}

pub fn set_max_priority() {
    unimplemented!()
    // use std::io::Error;
    // unsafe {
    //     let pthread_t = libc::pthread_self();
    //     let mut param: libc::sched_param = std::mem::zeroed();
    //     let mut policy = 0i32;
    //     if libc::pthread_getschedparam(pthread_t, &mut policy, &mut param) != 0 {
    //         panic!("pthread_getschedparam: {}", Error::last_os_error());
    //     }
    //     let (old, new) = if policy == libc::SCHED_OTHER {
    //         let pid = std::process::id();
    //         let old = libc::getpriority(libc::PRIO_PROCESS, pid);
    //         if libc::setpriority(libc::PRIO_PROCESS, pid, -20) == -1 {
    //             panic!("setpriority: {}", Error::last_os_error());
    //         }
    //         (old, -20)
    //     } else {
    //         let old = param.sched_priority;
    //         param.sched_priority = libc::sched_get_priority_max(policy);
    //         if libc::pthread_setschedparam(pthread_t, policy, &param) != 0 {
    //             panic!("pthread_setschedparam: {}", Error::last_os_error());
    //         }
    //         (old, param.sched_priority)
    //     };
    //     log::info!("priority {old}->{new}");
    // }
}

pub fn affinity_bind_to_cpu(_cpu_core: usize) {
    // unsafe {
    //     let mut cpuset: libc::cpu_set_t = std::mem::zeroed();
    //     libc::CPU_ZERO(&mut cpuset);
    //     libc::CPU_SET(cpu_core, &mut cpuset);
    //     // libc::pthread_setaffinity_np(libc::pthread_self(),std::mem::size_of::<libc::cpu_set_t>(),&cpuset);
    //     if libc::sched_setaffinity(
    //         libc::getpid(),
    //         std::mem::size_of::<libc::cpu_set_t>(),
    //         &cpuset,
    //     ) != 0
    //     {
    //         panic!("sched_setaffinity: {}", std::io::Error::last_os_error());
    //     }
    // }
}

#[cfg(not)]
pub fn get_hostname() -> String {
    const BUF_LEN: usize = 64;
    let mut hostname_buf = [0u8; BUF_LEN];
    unsafe {
        if libc::gethostname(hostname_buf.as_mut_ptr().cast(), BUF_LEN) == -1 {
            panic!("{}", std::io::Error::last_os_error());
        }
        let len = libc::strlen(hostname_buf.as_ptr().cast());
        String::from_utf8_unchecked(hostname_buf[..len].to_vec())
    }
}
