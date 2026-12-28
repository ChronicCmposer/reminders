# libreminders

Shared contract for the Mac bridge and the container stdio bridge: error codes,
tool argument and result types, JSON schemas, due-time validation, `config.json`
parsing, and PKI path constants.

## Contract

- Tools: `create_reminders`, `update_reminders`, `delete_reminders`, and
  `list_reminders`. Tool names and the minimal server instructions live in
  `libreminders::schema`.
- Per-item results are aligned by index and serialize as
  `{"ok": true, "id": "...", "ref": "..."}` (with `ref` omitted when absent) or
  `{"ok": false, "error": "<code>", "message": "..."}`. `ok` is a strict boolean
  literal, so mismatched shapes fail to deserialize.
- `create_reminders` items require `title`, `due`, and optional `notes` and
  `ref`. `update_reminders` patches require `id` and at least one of `title`,
  `due`, and `notes`. `delete_reminders` takes `ids`. `list_reminders` takes an
  empty object and returns `{reminders, canary}`.
- `due` values are RFC 3339 timestamps with an explicit offset. Validation uses
  `jiff` for calendar and instant checks and a strict RFC 3339 shape check
  first, so it accepts the same subset as the Objective-C FFI parser: `T` or
  `t`, optional fractional seconds (fractions beyond nine digits are truncated
  to nanoseconds, as the FFI parser does), and `Z`/`z` or `±HH:MM` with offset
  hour at most 23 and minute at most 59. Missing, date-only, offset-less, or
  non-RFC-3339 values are `invalid_due`; values earlier than
  `now + min_lead_seconds` are `due_too_soon`.
- Empty or whitespace-only `title`, `id`, and `ref` values and an update patch
  with no fields are `invalid_argument`; `notes` may be empty.
- Validation returns parsed `ValidatedDue`, `ValidatedCreateItem`, and
  `ValidatedUpdatePatch` values. The original `due` text is preserved for the
  FFI call.
- `config.json` has `list_name` (required), optional cached `list_id`,
  `min_lead_seconds` (default 120), `advertise_subnet` (default
  `10.211.55.0/24`), `port` (default 0), and `log_level` (default `info`).
  Unknown keys return `config_unknown_key`; malformed values or missing
  `list_name` return `config_invalid`.
- PKI and path constants are in `libreminders::paths` (`pki`, `ca.crt`,
  `server.crt`, `server.key`, `client.crt`, `client.key`, the Application
  Support directory, the Linux install directory, and the client env names).

## Trade-off

The strict RFC 3339 pre-check duplicates the grammar already enforced by the
Objective-C FFI parser instead of accepting jiff's wider Temporal grammar
(space separators, second-less times, and `±HH` offsets). Accepting the wider
grammar would let a due pass validation and fail later at the FFI boundary,
which would turn a per-item `invalid_due` into an internal error; the extra
check keeps both sides aligned.
