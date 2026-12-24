fn main() {
    println!("cargo:rerun-if-changed=src/desktop.cpp");
    println!("cargo:rerun-if-changed=src/nvenc.cpp");
    println!("cargo:rerun-if-changed=src/nvEncodeAPI.h");
    println!("cargo:rustc-link-lib=d3dcompiler");
    cc::Build::new()
        .cpp(true)
        .file("src/desktop.cpp")
        .file("src/nvenc.cpp")
        .flag_if_supported("/EHsc")
        .compile("desktop");
    println!("cargo:rustc-link-lib=d3d11");
    println!("cargo:rustc-link-lib=dxgi");
}
