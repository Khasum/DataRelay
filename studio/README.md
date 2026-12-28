# DataRelay Studio

Studio is a small Tauri 2 desktop editor for the existing DataRelay configuration schema. The UI is Vue 3 and TypeScript. The Rust side calls `datarelay-engine::load_config` and `validate_config` through a path dependency, so `check-config` and save use the Engine validator instead of a second, divergent runtime implementation.

## Development

From this directory, run the following commands.

```powershell
npm install
npm run dev                 # browser preview at http://localhost:1420
npm run typecheck
npm test
npm run lint
npm run build
npm run tauri dev          # desktop window, requires Rust and Tauri host dependencies
```

The default browser preview keeps a draft in `localStorage` when the Tauri commands are unavailable. Desktop `读取`, `check-config`, and `保存` operate on the path in the toolbar. Saving always validates the JSON with the same Engine schema before writing it.

## Packaging

```powershell
npm run tauri build        # Windows MSI from Windows
```

On x86-64 Linux, install the Tauri 2 WebKitGTK/GTK build prerequisites documented by Tauri, then run `npm run tauri build`; this project requests the `deb` bundle. The repository has not claimed a Linux build or a target device build until that command is run on the target platform. ARM/Orin is outside this M5 acceptance and is not represented by a bundle target.

## Schema and migration boundary

Only fields already accepted by M3 Engine schema version 1 are presented: `schema_version`, `project_id`, `revision`, `protocols`, `inputs`, `outputs`, `routes`, integer field formats, fixed framing, UDP output, route mappings, and the M2 queue values. M4 fields are intentionally not guessed or serialized. Existing M3 JSON can be opened directly. A future M4 upgrade needs an explicit migration step that updates `schema_version`, preserves unknown fields according to its published rule, and adds tests before Studio exposes those fields.
