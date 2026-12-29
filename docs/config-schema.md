# Configuration schema and boundaries

`config/datarelay.schema.json` describes schema version `1`. It is the
schema-only layer. It checks object shape, required fields, primitive types,
boolean `enabled` values, non-negative `framing.fixed_bytes`, and unknown
properties. It intentionally leaves mode/adapter combinations, socket
addresses, endpoint references, and route scope agreement to runtime
validation. The `x-runtime-semantic-constraints` field lists that second layer.

The Rust engine is the runtime source of truth and applies
`serde(deny_unknown_fields)` before binding any socket. `scripts/m7_validate.py`
checks four schema-only negative cases and eight runtime negative cases. The
runtime cases cover enabled/disabled routes, framing sizes, adapter/mode pairs,
invalid and mismatched localhost scopes, and unknown fields. It also runs the
built engine against both checked-in examples, so a schema-only pass cannot be
mistaken for a `--check-config` pass.

The examples are deliberately sanitized. `config/thermal-demo.json` uses a
fixed three-byte TCP input and UDP output. `config/m4-three-link-sanitized.json`
uses MapObj TCP inputs and FVUss UDP outputs on loopback addresses. Replace
addresses, protocol identifiers, and deployment scopes for a site. Never copy
the loopback ports into a production network without checking ownership.

Current runtime boundaries are explicit.

- `schema_version` must be `1`, and `project_id` must be non-empty.
- Endpoints require valid non-zero `SocketAddr` values. Port `0` is rejected.
- Protocol fields are integer types supported by the engine. Unknown fields are
  rejected at parse time.
- Routes support `fifo` and `latest-only` queues with `drop_newest`; the
  `backpressure` mode is rejected. MapObj routes require `latest-only`.
- UDP application fragmentation, TCP output, floating point fields, bitfields,
  and remote production reachability remain outside this preview.

The schema file is a portable editor aid. Deployment should always finish with
`datarelay-engine --check-config <path>`, which applies the semantic checks
used before the process reports `READY`.
