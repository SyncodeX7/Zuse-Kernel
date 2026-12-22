pub mod frames;
pub mod heap;
pub mod kernel_wx;
pub mod map;
pub mod paging;
pub mod user;

pub fn report() {
    println!(
        "heap: {} KiB used of {} KiB",
        heap::used() / 1024,
        heap::size() / 1024
    );
    map::print_summary();
    let (bytes, regions) = frames::stats();
    println!(
        "frames: {} MiB free in {} regions",
        bytes / (1024 * 1024),
        regions
    );
    let (gib, root) = paging::describe();
    println!("paging: {} GiB direct map, cr3 {:#x}", gib, root);
    if let Some((width, height)) = crate::console::screen() {
        println!("display: {}x{}", width, height);
    }
}
