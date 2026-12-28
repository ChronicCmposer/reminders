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
  `ca.key`, `server.crt`, `server.key`, `client.crt`, `client.key`, the
  Application Support directory, the Linux install directory, and the client
  env names).

## PKI

`libreminders::pki` generates and validates the private CA and the server and
client certificates with `rcgen` and `ring`.

- `generate_pki(dir, local_hostname)` writes `ca.key`, `ca.crt`, `server.key`,
  `server.crt`, `client.key`, and `client.crt` into `dir`. It never overwrites
  an existing file: if any target path exists, generation fails with
  `PkiError::AlreadyExists` and writes nothing. Files are created with mode
  `0600` and the PKI directory with mode `0700`.
- The CA has CN `Reminders Bridge CA`, CA basic constraints with path length 0,
  key usages `keyCertSign`, `cRLSign`, and `digitalSignature`, and is valid for
  `CERT_VALIDITY_DAYS` (3653, about ten years) from generation with a one-day
  backdating allowance for clock skew.
- The server certificate has CN and SAN `DNS:<LocalHostName>.local`, a second
  SAN `DNS:*.local`, and extended key usage `serverAuth`.
- The client certificate has CN `opencode-connor-debian` and extended key usage
  `clientAuth`.
- `validate_pki(paths, server_name)` checks that all six files exist, are
  regular files with mode `0600`, and complete an in-memory mTLS handshake using
  the CA, server certificate, client certificate, and `server_name` (the SRV
  target hostname). A missing file, bad mode, mismatched key, certificate not
  signed by the CA, or a server name outside the SANs fails validation.

## TLS transport

`libreminders::tls` builds the rustls configurations with the `ring` provider.

- `server_config(paths)` requires a client certificate signed by the CA in
  `ca.crt`; `server_cert` and `server_key` must match. `client_config(paths)`
  loads the CA root store and the client certificate and key identity.
- `tls_acceptor(paths)` and `tls_connector(paths)` wrap those configurations for
  `tokio_rustls`.
- `server_name_from_srv_target(srv_target)` converts the Bonjour SRV target into
  the rustls `ServerName` used as SNI and for certificate verification,
  stripping a trailing dot. The server certificate carries both
  `DNS:<LocalHostName>.local` and `DNS:*.local`; rustls-webpki requires at least
  two labels after a wildcard label, so verification matches the exact
  `<LocalHostName>.local` value and does not accept an arbitrary other
  `<name>.local` (see defect `R5-01`).

## Trade-off

The strict RFC 3339 pre-check duplicates the grammar already enforced by the
Objective-C FFI parser instead of accepting jiff's wider Temporal grammar
(space separators, second-less times, and `±HH` offsets). Accepting the wider
grammar would let a due pass validation and fail later at the FFI boundary,
which would turn a per-item `invalid_due` into an internal error; the extra
check keeps both sides aligned.

The TLS stack uses rustls's deprecated `ring` default provider because the
`aws-lc-rs` provider needs a native CMake build that this Bazel-only repository
does not carry; post-quantum key exchange is not required for the local mTLS
link.
