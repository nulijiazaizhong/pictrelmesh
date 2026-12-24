fn main() {
    println!("cargo:rerun-if-changed=rendezvous.proto");
    protobuf_codegen::Codegen::new()
        .pure()
        .include(".")
        .input("rendezvous.proto")
        .cargo_out_dir("messages")
        .run_from_script();
}
