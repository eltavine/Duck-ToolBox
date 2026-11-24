# duck-identity

Deterministic device identity derivation shared by Device Faker and future
identifier surfaces.

One 32-byte seed feeds HKDF-SHA256 with a length-prefixed label/context pair for
every value. The generated `IdentityPlan` message in
[`proto/identity.proto`](proto/identity.proto) is the versioned contract;
`prost-build` generates the Rust model at build time and `protox` compiles the
schema without a host `protoc` binary. The same model serializes to protobuf for
durable wire use and to JSON for the process-local Java projection.

Derived values follow platform formats:

| Value | Format |
| --- | --- |
| SSAID key | 32 bytes; the hook layer HMACs the signer certificate material |
| IMEI | 15 digits with a Luhn check digit and family TAC |
| MEID | 14 uppercase hex characters |
| Serial | 14 uppercase alphanumeric characters |
| IMSI | 15 digits with a fixed test-network prefix |
| ICCID | 20 digits with a Luhn check digit |
| MediaDrm ID | 32 bytes |
| Advertising/App Set ID | RFC 4122 version 4 UUID |

```sh
cargo test -p duck-identity
```

The crate is pure host-testable code; it has no JNI, Android or filesystem
dependency. It is MIT-licensed like the rest of the workspace.
