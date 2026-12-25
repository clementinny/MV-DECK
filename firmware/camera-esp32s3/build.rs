//! Link with the esp-hal memory map. linkall.x must come last.
fn main() {
    println!("cargo:rustc-link-arg=-Tlinkall.x");
}
