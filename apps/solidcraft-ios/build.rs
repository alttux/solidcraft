#![forbid(unsafe_code)]

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("ios") {
        // iOS gives the main thread a 1 MiB stack by default (unlike macOS's 8 MiB); SolidCraft's
        // UI and kernel paths (e.g. `documents::swap_in` when creating/switching tabs and geometry
        // evaluation) need 8 MiB just like desktop (`apps/solidcraft/build.rs`, #15438).
        println!("cargo:rustc-link-arg-bin=solidcraft-ios=-Wl,-stack_size,0x800000");
    }
}
