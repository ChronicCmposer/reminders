# reminders-ffi

The single C ABI between the Rust bridge and EventKit/ReminderKit. The public
header is `core/ffi/include/reminders_ffi.h`. The Mac implementation is
`core/ffi/reminders.m` plus `core/ffi/reminderkit_shim.m`, built as
`//core/ffi:reminders_ffi_dylib` for arm64 macOS. The Linux test double is
`core/ffi/stub.c`, built as `//core/ffi:stub` and tested by
`//core/ffi:stub_test`.

## Contract

- Every function returns `rf_status` (except `rf_authorization_status`, which
  returns the authorization enum, and the free functions). `RF_OK` is zero.
- On failure, pointer and count output parameters are set to `NULL`/`0`
  before validation and work; scalar outputs such as `out_urgent` are written
  only on success and keep the caller-initialized value on failure.
- All returned strings are heap allocations owned by the caller and released
  with `rf_string_free`.
- Reminder arrays are released with `rf_reminders_free`; calendar arrays with
  `rf_calendars_free`. The array free functions also release each nested
  string, so callers must not free nested strings separately.
- `notes` is `NULL` when a reminder has no notes. `due` is `NULL` only when a
  reminder has no due date; the bridge works with timed reminders only.
- `due` values use RFC 3339 with an explicit numeric offset
  (`YYYY-MM-DDTHH:MM:SS±HH:MM`, optional fractional seconds). The Mac
  implementation parses the string into `NSDateComponents` with an explicit
  fixed-offset `NSTimeZone` and formats stored components back with the
  explicit offset.
- `rf_create_reminder`, `rf_update_reminder`, and `rf_delete_reminder` operate
  on incomplete reminders. Completed or unknown ids return
  `RF_ERR_NOT_ACTIVE` or `RF_ERR_NOT_FOUND`.
- `rf_set_urgent` sets the ReminderKit Urgent flag through
  `REMReminderChangeItem.urgentAlarmContext.setIsUrgentStateEnabledForCurrentUser:`,
  saves synchronously, then fetches the reminder again and reads
  `REMReminder.urgentAlarmContext.isUrgentStateEnabledForCurrentUser` back. A mismatch returns
  `RF_ERR_URGENT_UNCONFIRMED`. A missing ReminderKit framework, class, or
  selector returns `RF_ERR_URGENT_UNAVAILABLE`.
- `rf_reminderkit_probe` returns `RF_OK` when ReminderKit loads and every
  required class and selector is present. Otherwise it returns
  `RF_ERR_URGENT_UNAVAILABLE` and writes a semicolon-separated list of the
  missing classes/selectors into `out_missing_selectors` (an empty string on
  success). The caller always frees that string.
- `rf_list_reminder_calendars` returns each reminder calendar's id, title,
  source title, and raw EventKit source type so the bridge can decide the
  iCloud check without another FFI revision.
- `rf_request_full_access` waits at most 120 seconds for the system prompt;
  `rf_list_incomplete_reminders` waits at most 30 seconds for the fetch and
  cancels the request on timeout. Both return `RF_ERR_TIMEOUT` when the bound
  expires.
- `rf_bonjour_register` advertises the `_reminders-bridge._tcp` service on one
  interface index with TXT entries `path=<txt_path>` and `v=<txt_version>`. It
  rejects an interface index or port of zero, overlong TXT values (more than 255
  bytes per entry), and null or empty arguments with `RF_ERR_INVALID_ARGUMENT`
  and always clears `out_registration` before returning. The callback receives a
  `status` of `0` on successful registration and a non-zero DNS-SD error code (or
  `-1` for a local socket/thread failure) plus the registered instance name.
  `rf_bonjour_deregister` stops the callback thread, cancels the registration,
  releases the handle, and returns `RF_ERR_INVALID_ARGUMENT` on a null handle.
- Interface enumeration lives in the Rust bridge (`core/bridge/src/interface.rs`)
  over `getifaddrs`; the FFI exposes only the Bonjour registration boundary.

## Bonjour implementation

The Mac `core/ffi/bonjour.m` builds the TXT record in DNS-SD wire format, calls
`DNSServiceRegister` with the interface index and network-order port, and polls
`DNSServiceRefSockFD` on a dedicated thread with a 100 ms poll interval to drive
`DNSServiceProcessResult`. DNSService symbols come from `libSystem`; no separate
DNS-SD library is linked. Trade-off: a dedicated poll thread avoids libdispatch
queue lifetime rules and makes deregistration race-free, at the cost of one
thread per registration and up to 100 ms shutdown latency. The Linux stub records
the registration, invokes the callback synchronously with status `0`, and
validates the same arguments.

## Concurrency and errors

All EventKit and ReminderKit calls are serialized behind one lock and one
`EKEventStore` instance because EventKit stores are not thread-safe; the lock
is held across the EventKit call, which is the accepted trade-off for avoiding
interleaved store mutations. The Linux stub serializes its in-memory state
with a mutex. Objective-C exceptions are caught at the C boundary and reported
as `RF_ERR_INTERNAL`; they never unwind into Rust.

## Linux stub

`core/ffi/stub.c` keeps reminders in memory for tests. It seeds one reminder
calendar with id `stub-calendar`, title `Reminders`, source title `iCloud`,
source type `2`. Reminder ids are deterministic in creation order:
`stub-reminder-000001`, `stub-reminder-000002`, and so on. Authorization is
always `RF_AUTH_FULL_ACCESS` and the selectors probe always succeeds.
