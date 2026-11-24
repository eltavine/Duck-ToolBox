//! Compiles the versioned identity contract from `proto/identity.proto`.
//!
//! `protox` is a pure-Rust protobuf compiler, so the generated Rust bindings do
//! not depend on a host `protoc` binary. `prost-build` owns the code
//! generation; serde attributes let the same generated message feed the
//! process-local Java projection without a second hand-written model.

fn main() {
    println!("cargo:rerun-if-changed=proto/identity.proto");

    let descriptors = protox::compile(["proto/identity.proto"], ["proto"])
        .expect("failed to compile proto/identity.proto");
    let mut config = prost_build::Config::new();
    config.type_attribute(".", "#[derive(serde::Serialize, serde::Deserialize)]");
    config.field_attribute(".", "#[serde(default)]");
    config
        .compile_fds(descriptors)
        .expect("failed to generate identity bindings");
}
