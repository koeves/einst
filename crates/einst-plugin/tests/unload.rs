//! No background job of the plugin outlives its last
//! instance (a host may unload the library right after).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

#[test]
fn the_last_instance_waits_for_background_jobs() {
    let plugin = einst_plugin::EinstPlugin::default();
    let done = Arc::new(AtomicBool::new(false));
    let d = done.clone();
    dreist_engine::jobs::spawn("unload-test", move || {
        std::thread::sleep(Duration::from_millis(300));
        d.store(true, Ordering::Release);
    })
    .unwrap();
    drop(plugin);
    assert!(done.load(Ordering::Acquire), "the job finished before the instance was gone");
    assert_eq!(dreist_engine::jobs::running(), 0);
}
