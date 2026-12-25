fn main() {
    println!("cargo:rerun-if-changed=src/desktop.cpp");
    println!("cargo:rerun-if-changed=src/nvenc.cpp");
    println!("cargo:rerun-if-changed=src/decode.cpp");
    println!("cargo:rerun-if-changed=src/processor.h");
    println!("cargo:rerun-if-changed=src/adapter.h");
    println!("cargo:rerun-if-changed=src/encode.cpp");
    for library in ["mfplat", "mfuuid", "wmcodecdspuuid", "ole32", "delayimp"] {
        println!("cargo:rustc-link-lib={library}");
    }
    println!("cargo:rustc-link-arg=/DELAYLOAD:mfplat.dll");
    println!("cargo:rerun-if-changed=src/nvEncodeAPI.h");
    println!("cargo:rustc-link-lib=d3dcompiler");
    cc::Build::new()
        .cpp(true)
        .file("src/desktop.cpp")
        .file("src/decode.cpp")
        .file("src/encode.cpp")
        .file("src/nvenc.cpp")
        .flag_if_supported("/EHsc")
        .compile("desktop");
    println!("cargo:rustc-link-lib=d3d11");
    println!("cargo:rustc-link-lib=dxgi");
}
