# reminders_bridge service logic

Mac-side service behaviour that needs neither a socket nor a Mac, tested on Linux
against the fake backend and the FFI stub.

## ReminderBackend

`ReminderBackend` is the only boundary between the service logic and the
`reminders-ffi` C ABI. `FfiBackend` calls the C functions and maps `rf_status`
values to `libreminders` error codes (`RF_ERR_INVALID_ARGUMENT` to
`invalid_argument`, `RF_ERR_UNAUTHORIZED` to `unauthorized`, `RF_ERR_NOT_FOUND`
to `not_found`, `RF_ERR_NOT_ACTIVE` to `not_active`, `RF_ERR_URGENT_UNAVAILABLE`
and `RF_ERR_URGENT_UNCONFIRMED` to `urgent_unconfirmed`, and the remaining
statuses to `internal_error`). `FakeBackend` is the in-memory test double with
failure injection.

The iCloud list check is `ReminderBackend::is_icloud_source(source_title,
source_type)`. The default treats EventKit source type 2 (CalDAV) with a
case-insensitive title `iCloud` as the iCloud source. The exact discriminator is
still an open item from the spikes; keeping it in this one method lets Phase 11
adjust it without touching preflight logic.

## Preflight

`run_preflight(backend, config_path, interface_checker)` runs, in order:

1. `config`: load and parse `config.json`.
2. `interface`: call the injected `InterfaceChecker` with `advertise_subnet`.
3. `authorization`: require EventKit full access, calling `request_full_access`
   when the current status is not already full access.
4. `list`: find the configured list by exact title, prefer iCloud calendars when
   several share the title, refuse a non-iCloud list (`not_icloud`), and cache
   the resolved `list_id` back to `config.json` (atomic write, mode 0600) when it
   is missing, stale, or points to a non-matching list. A valid cached
   `list_id` avoids the write.
5. `reminderkit probe`: require every required ReminderKit class and selector.
6. `reminderkit read`: read the Urgent flag of the first active reminder when
   the list has one; an empty list records `no reminders to read`, and the
   startup canary covers the empty-list write path.

`PreflightReport` keeps every completed step and the failure step, and
`render()` prints one line per step plus `preflight: ok` or `preflight: failed`.
The CLI uses `SystemInterfaceChecker`, which enumerates IPv4 interfaces with
`getifaddrs` and selects the single address inside `advertise_subnet`; zero
matches fail with `interface_not_found` and several matches fail with
`interface_ambiguous`.

## Operations

- `list_reminders` returns active timed reminders as `{id, title, due, notes?}`
  with `due` echoed exactly as stored, plus the last canary result. Reminders
  with no due date are omitted because the bridge contract is timed-only.
- `create_reminders` validates each item, resolves `ref` in the in-memory memo,
  creates the reminder, sets Urgent, reads Urgent back, and deletes the new
  reminder if Urgent cannot be confirmed. A failed rollback delete returns
  `rollback_failed` with the reminder id in the message.
- `update_reminders` validates each patch, checks that the id is active, captures
  the previous title, due, and notes, applies the patch, sets and reads back
  Urgent, and restores the previous values if Urgent cannot be confirmed. A
  failed restore returns `rollback_failed` with the reminder id in the message.
  Updating an untimed reminder is refused with `invalid_argument`.
- `delete_reminders` checks that each id is active before deleting it; completed
  and unknown ids report `not_active`.
- Results are aligned by index and best effort: one failed item never stops the
  rest of the batch.

## Ref memo

`ref` maps to reminder ids in a process-memory `HashMap`. A create whose ref maps
to an active reminder returns that id and echoes the ref without creating a
duplicate. If the mapped reminder is completed or deleted, the ref creates a new
reminder and updates the memo. Without a ref, every create makes a new reminder.

## Canary

`Service::new` runs the canary at startup. The canary creates a reminder titled
`Reminders Bridge Canary` due about ten years from the clock value, sets Urgent,
reads it back, and deletes it. Any failure attempts a cleanup delete, stores the
failure in the last canary result, and reports it through `LogSink::error`.
`Service::tick_canary` runs the canary again when 24 hours have passed since the
last run, for the server loop wired in Phase 6. A concurrent run request while a
canary is already in progress is skipped instead of starting a second canary.
`list_reminders` attaches the last stored result as its top-level `canary` field.

## MCP server

`reminders-bridge` without `--check` loads and validates config, initializes
file logging, runs preflight, runs the startup canary, and serves MCP over mTLS.
The listener binds the interface IPv4 address selected by preflight and the
config `port` (0 selects an ephemeral port). `server::serve` terminates TLS with
rustls, routes only `/mcp` to `StreamableHttpService`, and returns 404 for other
paths.

The four tools use the `libreminders` schemas and the rmcp tool router. Their
descriptions carry the constraints: timed reminders only, Urgent set
automatically, explicit RFC 3339 offset, `min_lead_seconds` lead time, ids from
`list_reminders`, per-item results, and the `canary` field. Initialize
instructions are exactly `libreminders::SERVER_INSTRUCTIONS`; server info is
`reminders-bridge` version `0.1.0`. `list_reminders` failures return a structured
tool error result with the `ErrorDetail` fields; batch tools return per-item
results with their error codes.

The CLI uses `SystemInterfaceChecker` and a real Bonjour registration, so serve
mode advertises on the selected Parallels interface.

## Interface binding and Bonjour

`interface::list_interfaces` enumerates IPv4 addresses via `getifaddrs` plus
`if_nametoindex`, sorted by name and address. `select_interface` parses the
`advertise_subnet` CIDR and requires exactly one matching address, returning
`interface_not_found` or `interface_ambiguous` otherwise.
`SystemInterfaceChecker` combines the two for preflight and the serve loop.

Serve mode follows the fixed startup sequence: preflight, bind the listener on
the selected interface IPv4 address and configured port (0 selects an ephemeral
port), construct the MCP service, then register `_reminders-bridge._tcp` with the
instance `Reminders Bridge` and TXT `path=/mcp`, `v=1` on the selected interface
index with the bound port. The listener binds IPv4 only; IPv6 addresses in the
resolved DNS set are ignored. The bind sets `SO_REUSEADDR` so an interface
address change can rebind the same port.

`serve_forever` re-checks the interface every `INTERFACE_RECHECK_SECONDS` (5 s).
If the selection changes, it drops the old listener and Bonjour registration,
binds the new address on the same port, and registers again. If the interface
disappears or is ambiguous, it drops the listener and registration and keeps
polling; an enumeration error keeps the current listener and is logged once per
distinct error. Dropping the endpoint on shutdown deregisters Bonjour and joins
the DNS-SD callback thread. A failed startup bind or Bonjour registration exits
non-zero after logging.

`BonjourRegistration` wraps the FFI handle, passes a `Mutex`-backed callback state
with the optional `LogSink`, and deregisters on `Drop`. The callback logs success
or failure and stores the latest status; it never unwinds across the C boundary.

## Logging

`logging::init_file_logging` writes `reminders-bridge.log` in the Application
Support directory using the config `log_level` (trace, debug, info, warn,
error; an invalid value returns `config_invalid` before a file is created).
`SizeCappedWriter` rotates at 5 MiB and keeps 5 files, with file mode 0600 and
directory mode 0700. `tracing-appender`'s non-blocking worker feeds the writer,
and dropping the returned `LoggingGuard` flushes pending records.

Trade-off: size-capped rotation lives in `SizeCappedWriter` because
`tracing-appender` 0.2.6's rolling appender rotates by time, not size.

## CLI

`reminders-bridge --check` loads the config from
`~/Library/Application Support/reminders-bridge/config.json`, prints the
preflight report, and exits 0 on success and 1 on failure; unknown arguments exit
2. Without `--check` the CLI runs the MCP server described above.

## Trade-offs

- An FFI `update` error is treated as leaving the stored reminder unchanged,
  because the Objective-C implementation commits the update in one EventKit save;
  restore runs only after a successful apply followed by an Urgent failure.
- Preflight's read-only ReminderKit read is skipped when the list is empty
  because `rf_get_urgent` needs a reminder identifier; the startup canary then
  exercises the write/read/delete path before the server accepts requests.
- The container build links the Linux FFI stub; the Mac FFI dylib link is wired
  when the release bundle is cross-built.
- A listener bind uses a pinned `socket2` socket with `SO_REUSEADDR` instead of
  `TcpListener::bind` so interface changes can rebind the same port without
  waiting for old connections to leave `TIME_WAIT`.
- Interface re-check errors that are not `interface_not_found` or
  `interface_ambiguous` keep the current listener and registration, because a
  transient enumeration failure is not evidence that the interface changed.
