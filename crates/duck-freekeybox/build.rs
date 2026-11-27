//! Compiles the vendored FreeKeybox `.proto` contracts and AIP-193 error details.
//!
//! Uses pure-Rust `protox` + `prost-build` so builds stay offline and never require
//! an external `protoc` binary.

const PROTOS: &[&str] = &[
    "proto/freekeybox/kernel/v1/geo.proto",
    "proto/freekeybox/kernel/v1/options.proto",
    "proto/freekeybox/client_auth/v1/devices.proto",
    "proto/freekeybox/client_auth/v1/errors.proto",
    "proto/freekeybox/client_auth/v1/session.proto",
    "proto/freekeybox/entitlements/v1/entitlements.proto",
    "proto/freekeybox/entitlements/v1/errors.proto",
    "proto/freekeybox/entitlements/v1/quota.proto",
    "proto/freekeybox/entitlements/v1/registration.proto",
    "proto/freekeybox/entitlements/v1/subscriptions.proto",
    "proto/freekeybox/inventory/v1/errors.proto",
    "proto/freekeybox/inventory/v1/keybox.proto",
    "proto/freekeybox/afdian/v1/claims.proto",
    "proto/freekeybox/afdian/v1/errors.proto",
    "proto/google/rpc/error_details.proto",
];

fn main() {
    println!("cargo:rerun-if-changed=proto");
    println!("cargo:rerun-if-changed=proto/buf/validate/validate.proto");
    for path in PROTOS {
        println!("cargo:rerun-if-changed={path}");
    }

    let descriptors =
        protox::compile(PROTOS, ["proto"]).expect("failed to compile FreeKeybox proto schemas");
    let mut config = prost_build::Config::new();
    // Upstream google/rpc/error_details.proto comments contain indented JSON/proto snippets
    // that rustdoc would otherwise attempt to compile as Rust doctests.
    config.disable_comments([".google.rpc"]);
    config
        .compile_fds(descriptors)
        .expect("failed to generate FreeKeybox protobuf bindings");
}
