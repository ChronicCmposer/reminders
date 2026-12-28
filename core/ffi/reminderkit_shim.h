#ifndef REMINDERKIT_SHIM_H
#define REMINDERKIT_SHIM_H

#include <stdbool.h>
#include "include/reminders_ffi.h"

__attribute__((visibility("hidden"))) rf_status rf_reminderkit_get_urgent(const char *reminder_id, bool *out_urgent);
__attribute__((visibility("hidden"))) rf_status rf_reminderkit_set_urgent(const char *reminder_id, bool urgent);

#endif
