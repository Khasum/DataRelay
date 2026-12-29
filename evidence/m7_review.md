# M7 review record

## Acceptance scope

- CI workflow runs Rust format, Clippy with `-D warnings`, workspace tests and
  build, Studio test/typecheck/build, and configuration validation on Ubuntu
  and Windows.
- Configuration examples are checked by the built engine. An unknown field is
  intentionally rejected by `scripts/m7_validate.py`.
- Release, schema, deployment, and rollback boundaries are documented.
- M4's final three-route and graceful-shutdown evidence is retained from
  `d0f26e8` in `evidence/m4_acceptance.json` and `evidence/m4_review.md`.
- `scripts/m7_validate.py` verifies imported environment evidence from
  `phase/environment-validation@4fe7958`, including 200-frame native Orin
  Engine cross-run and 200-frame physical-link results plus all listed raw
  artifact paths.

## Four review principles

1. **Correctness** — every CI command is a direct command with a non-zero exit
   propagated. Evidence is generated only after the command succeeds.
2. **Performance** — M6 benchmark records remain historical evidence. M7 adds
   no performance multiplier and identifies queueing, packetization, and
   network I/O as the likely bottlenecks to measure on a target.
3. **Minimality** — the Studio preview has one typed helper and no runtime
   dependency. It can be removed as a self-contained `studio/` package if a
   later Studio implementation supersedes it.
4. **Hidden rules** — unknown configuration keys, unsupported queue modes,
   port zero, missing semantic checks, and unverified Orin claims are made
   explicit. The validator proves unknown-key rejection through the binary.
   The imported physical run used a Windows Engine and external Python tools,
   so it does not imply an Orin Engine deployment. Native Tauri execution and
   a fresh Orin/systemd run remain outside M7 CI.

## Performance and removal notes

Potential bottlenecks are queue contention, MapObj packetization, UDP socket
I/O, and cross-host network behavior. The imported physical measurements are
historical evidence, not an M7 benchmark or production timing claim. The
`studio/` preview can be removed independently because the engine and
deployment scripts do not import it.
