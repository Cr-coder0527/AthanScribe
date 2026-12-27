fn main() {
    // Re-run codegen (and recompile the crate) when icons change, otherwise
    // `generate_context!` keeps the previously embedded icon bytes.
    println!("cargo:rerun-if-changed=icons");
    tauri_build::build()
}
