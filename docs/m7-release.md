# M7 open-source preview release

M7 packages the M4 runtime deployment surface with reproducible checks. The
workflow in `.github/workflows/ci.yml` runs the same Rust and Studio commands
on `ubuntu-latest` and `windows-latest`. A failing command stops its job and a
green job requires every command to return zero.

## Evidence from M2 through M6

The evidence files are historical records and are cited without extending
their claims.

| Stage | Evidence | What it supports | Boundary |
| --- | --- | --- | --- |
| M2 | `evidence/m2_acceptance.json`, `evidence/m2_review.md` | multi-route queue and TCP/UDP checks recorded by the M2 harness | local test host only |
| M3 | `evidence/m3_acceptance.json`, `evidence/m3_review.md` | MapObj decoder and golden vectors | no physical NIC or Orin proof |
| M4 | `evidence/m4_acceptance.json`, `evidence/m4_review.md` from `d0f26e8` | three independent routes, graceful shutdown/join, port rebind, scope validation, and real engine/sender/receiver process records | loopback process run; see M4 limitations |
| M5 | `phase/m5-studio@d973046` (the M4-based checkout contains no M5 evidence file) | records the available branch point without inventing Studio field results | no M5 CI or field validation is claimed here |
| M6 | `phase/m6-performance` evidence (`evidence/m6_acceptance.json`, `evidence/m6_review.md`) | benchmark and fault-harness records | benchmark host only, no multiplier is inferred |
| Environment validation | `phase/environment-validation@4fe7958`, imported `evidence/orin-native-engine-10gbe.json` and `evidence/orin-physical-validation.json` | validated historical Orin native Engine cross-run and physical-link run, including raw artifact presence | the physical-link Engine was Windows with external Orin Python tools, and the evidence is not an M7 CI run |

M7 adds CI and release checks. It does not convert historical environment
records into fresh M7 CI, native Tauri, or production evidence.

The release validator does verify the imported environment summaries and all
raw artifact paths listed by them. It records 200 matched frames with zero loss
for the historical native Orin Engine cross-run and 200 matched frames with
zero loss for the historical physical-link run. The latter used a Windows
Engine with external Python sender and receiver on Orin, so it does not prove
an Orin Engine deployment. The validator explicitly keeps Tauri native
execution, a fresh Orin run, and production network behavior outside M7 CI.

## Release boundary

Before publishing, retain the commit SHA, CI URLs, configuration hash, and
`evidence/m7_acceptance.json`. Publish only sanitized examples. Keep the PR
open for review and preserve the previous tag or branch as the rollback point.
