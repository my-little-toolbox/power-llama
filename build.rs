//! Gives its icons and its version to the program on Windows. Nothing to do on the other systems.

fn main() {
    println!("cargo:rerun-if-changed=assets/power-llama.ico");
    println!("cargo:rerun-if-changed=assets/plugin.ico");
    println!("cargo:rerun-if-changed=assets/poncho.ico");
    // Read by `program` in src/update/install.rs.
    println!("cargo:rerun-if-env-changed=POWER_LLAMA_RELEASE");
    #[cfg(windows)]
    winresource::WindowsResource::new()
        .set_icon("assets/power-llama.ico")
        // Read by src/desktop/windows.rs. Windows shows the program with the lowest number.
        .set_icon_with_id("assets/plugin.ico", "2")
        .set_icon_with_id("assets/poncho.ico", "3")
        .set("ProductName", "Power Llama")
        .set("FileDescription", "Power Llama")
        .compile()
        .expect("the resources of the program");
}
