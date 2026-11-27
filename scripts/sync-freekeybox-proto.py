#!/usr/bin/env python3
"""Sync customer-facing FreeKeybox .proto contracts from Keybox-Distribution-Backend.

Copies the exact upstream .proto files into `crates/duck-freekeybox/proto/` and exports the
pinned BSR dependencies (`google/rpc/error_details.proto` and `buf/validate/validate.proto`)
so `protox` + `prost-build` can compile the schema offline with no host `protoc`.
"""

from __future__ import annotations

import argparse
import json
import shutil
import subprocess
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
DEFAULT_BACKEND = REPO_ROOT.parent.parent / "Keybox" / "Keybox-Distribution-Backend"
PROTO_OUT = REPO_ROOT / "crates" / "duck-freekeybox" / "proto"
UPSTREAM_MANIFEST = REPO_ROOT / "crates" / "duck-freekeybox" / "UPSTREAM.json"

GOOGLEAPIS_MODULE = "buf.build/googleapis/googleapis:c17df5b2beca46928cc87d5656bd5343"
PROTOVALIDATE_MODULE = "buf.build/bufbuild/protovalidate:511051f7f4374c3ca873b53ae68a9288"

PROTO_FILES = (
    "freekeybox/kernel/v1/geo.proto",
    "freekeybox/kernel/v1/options.proto",
    "freekeybox/client_auth/v1/devices.proto",
    "freekeybox/client_auth/v1/errors.proto",
    "freekeybox/client_auth/v1/session.proto",
    "freekeybox/entitlements/v1/entitlements.proto",
    "freekeybox/entitlements/v1/errors.proto",
    "freekeybox/entitlements/v1/quota.proto",
    "freekeybox/entitlements/v1/registration.proto",
    "freekeybox/entitlements/v1/subscriptions.proto",
    "freekeybox/inventory/v1/errors.proto",
    "freekeybox/inventory/v1/keybox.proto",
    "freekeybox/afdian/v1/claims.proto",
    "freekeybox/afdian/v1/errors.proto",
)


def git_rev(repo: Path) -> str:
    result = subprocess.run(
        ["git", "-C", str(repo), "rev-parse", "HEAD"],
        check=True,
        capture_output=True,
        text=True,
    )
    return result.stdout.strip()


def export_bsr(module: str, proto_path: str, out_dir: Path) -> None:
    subprocess.run(
        ["buf", "export", module, "--path", proto_path, "-o", str(out_dir)],
        check=True,
    )


def sync(backend: Path, skip_bsr: bool) -> None:
    src_proto = backend / "proto"
    if not src_proto.is_dir():
        raise SystemExit(f"backend proto directory not found: {src_proto}")

    if PROTO_OUT.exists():
        if skip_bsr:
            shutil.rmtree(PROTO_OUT / "freekeybox", ignore_errors=True)
        else:
            shutil.rmtree(PROTO_OUT)
    PROTO_OUT.mkdir(parents=True, exist_ok=True)

    for rel in PROTO_FILES:
        src = src_proto / rel
        if not src.is_file():
            raise SystemExit(f"missing upstream proto: {src}")
        dst = PROTO_OUT / rel
        dst.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(src, dst)

    if not skip_bsr:
        export_bsr(GOOGLEAPIS_MODULE, "google/rpc/error_details.proto", PROTO_OUT)
        export_bsr(PROTOVALIDATE_MODULE, "buf/validate/validate.proto", PROTO_OUT)

    manifest = {
        "source": "Keybox-Distribution-Backend",
        "commit": git_rev(backend),
        "protos": list(PROTO_FILES),
        "bsr": {
            "googleapis": GOOGLEAPIS_MODULE,
            "protovalidate": PROTOVALIDATE_MODULE,
        },
    }
    UPSTREAM_MANIFEST.write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
    print(f"Synced {len(PROTO_FILES)} FreeKeybox protos from {manifest['commit'][:12]}")


def check(backend: Path) -> None:
    src_proto = backend / "proto"
    if not src_proto.is_dir():
        raise SystemExit(f"backend proto directory not found: {src_proto}")
    drifted = []
    for rel in PROTO_FILES:
        src = src_proto / rel
        dst = PROTO_OUT / rel
        if not src.is_file() or not dst.is_file() or src.read_bytes() != dst.read_bytes():
            drifted.append(rel)
    if drifted:
        raise SystemExit("FreeKeybox proto drift detected:\n  " + "\n  ".join(drifted))
    print(f"OK: {len(PROTO_FILES)} vendored FreeKeybox protos match {src_proto}")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--source",
        type=Path,
        default=DEFAULT_BACKEND,
        help="Path to Keybox-Distribution-Backend checkout",
    )
    parser.add_argument(
        "--skip-bsr",
        action="store_true",
        help="Only copy freekeybox/* protos; keep existing google/ and buf/ vendored protos",
    )
    parser.add_argument(
        "--check",
        action="store_true",
        help="Verify vendored freekeybox/* protos match --source without modifying files",
    )
    args = parser.parse_args()
    if args.check:
        check(args.source.resolve())
    else:
        sync(args.source.resolve(), args.skip_bsr)


if __name__ == "__main__":
    main()
