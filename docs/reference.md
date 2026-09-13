# Reference

## CLI families

`pisct --help` is the authoritative command index. It exposes these families:

| Family | Purpose |
| --- | --- |
| `workspace` | Explicitly named workspace administration |
| `ledger` | `create`, `status`, `apply-batch`, `definition`, `table`, `row`, `update`, and `purge` |
| `dashboard` | Launch the native read-only dashboard; `--foreground` keeps it attached |
| `host status` | Report thermal, memory, and disk pressure with recommended actions; optional `--json` |
| `run` | Supervise finite external commands and their cleanup |
| `commit` | Validate commit-message grammar |
| `self` | Manage PISCT's local executable and trusted startup-hook behavior |

Use family and leaf help for exact arguments. Ordinary PISCT commands run directly. `pisct run` is only for finite subprocess-producing work.

## Storage

The default registry is `<platform-data>/pisct/ledger/registry.db`. It maps workspace names to their ledger locations. A workspace is selected by name, never by the current directory. New workspaces use fresh storage. Old product data is not opened or migrated by the reduced product.

The database startup guard uses a stable `<database>.open.lock` file. It covers Turso startup only and reports nonblocking contention; it does not serialize normal ledger activity.

## Components

The distributable workspace has seven components: `pisct-cli`, `pisct-commit`, `pisct-dashboard`, `pisct-db`, `pisct-host`, `pisct-ledger`, and `pisct-process`. The dashboard remains a presentation library linked into the sole `pisct` executable. The package contains that executable, plugin metadata, startup-hook configuration, skills, documentation, the project license, NOTICE, and bundled third-party license material. Release metadata records all seven component versions.

## Package contract

`checks/lib/release_contract.py` owns the strict package shape. Incoming packages require the exact PISCT identity, version, Apple Silicon target, component inventory, checksums, safe regular archive members, and required documentation and license files. Existing PISCT identities or ambiguous installation residue require manual cleanup; the installer never treats legacy package contents as a valid current package.

The executable inventory is exactly `bin/pisct`. Historical two-executable archives are rejected by the current validator and require their corresponding historical installer.
