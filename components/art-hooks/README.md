# Shared ART hook backend

`art_hooks` owns the one LSPlant and ShadowHook instance that every embedded
Zygisk component in `libplayintegrityfix.so` shares. It initializes the backend
once per process, resolves ART symbols through xDL, loads component classes from
an in-memory DEX and exposes the LSPlant hook/deoptimize trampolines.

Language spoofing and Device Identity both use this layer; neither component
initializes or unloads ART hooks on its own. A failed setup reports
`Availability::resident` and the caller keeps the shared object mapped, because
ShadowHook installs process-wide signal handlers even when later steps fail.

Licensed under GPL-3.0-only. LSPlant, ShadowHook, xDL, DexBuilder and
parallel-hashmap remain under their upstream licenses; their pinned revisions
and license texts are part of the combined build output.
