use super::*;

fn compute_family_of(flags: &[vk::QueueFlags]) -> u32 {
    let families: Vec<_> = flags
        .iter()
        .map(|&f| vk::QueueFamilyProperties::default().queue_flags(f))
        .collect();
    separate_compute_family(&families, 0)
}

const UNIVERSAL: vk::QueueFlags =
    vk::QueueFlags::from_raw(vk::QueueFlags::GRAPHICS.as_raw() | vk::QueueFlags::COMPUTE.as_raw());

#[test]
fn configuring_the_surface_excludes_each_shared_queue_once() {
    let locks = QueueLocks::new(2, [2, 4, 4, 7]);
    assert_eq!(locks.others.lock().unwrap().len(), 2);
    locks.configure_surface(|| {
        assert!(*WGPU_QUEUE.locked.lock().unwrap());
        for family in [4, 7] {
            assert!(*locks.get(family, 0).locked.lock().unwrap());
        }
    });
    for family in [2, 4, 7] {
        locks.lock(family, 0);
        locks.unlock(family, 0);
    }
}

#[test]
fn a_failed_surface_configuration_releases_the_video_queues() {
    let locks = QueueLocks::new(1, [1, 2]);
    let result =
        std::panic::catch_unwind(|| locks.configure_surface(|| panic!("configuration failed")));
    assert!(result.is_err());
    locks.configure_surface(|| {});
}

#[test]
fn a_compute_only_family_is_preferred() {
    let families = [UNIVERSAL, UNIVERSAL, vk::QueueFlags::COMPUTE];
    assert_eq!(compute_family_of(&families), 2);
}

#[test]
fn another_graphics_family_still_keeps_compute_off_the_ui_queue() {
    let families = [UNIVERSAL, vk::QueueFlags::TRANSFER, UNIVERSAL];
    assert_eq!(compute_family_of(&families), 2);
}

#[test]
fn the_graphics_family_is_the_last_resort() {
    let families = [UNIVERSAL, vk::QueueFlags::TRANSFER];
    assert_eq!(compute_family_of(&families), 0);
}
