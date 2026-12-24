fn main() {
    println!("cargo:rerun-if-changed=src/desktop.cpp");
    cc::Build::new()
        .cpp(true)
        .file("src/desktop.cpp")
        .flag_if_supported("/EHsc")
        .compile("desktop");
    println!("cargo:rustc-link-lib=d3d11");
    println!("cargo:rustc-link-lib=dxgi");
}
