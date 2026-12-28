#ifndef REMINDERS_FFI_H
#define REMINDERS_FFI_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef enum {
    RF_OK = 0,
    RF_ERR_INVALID_ARGUMENT = 1,
    RF_ERR_UNAUTHORIZED = 2,
    RF_ERR_NOT_FOUND = 3,
    RF_ERR_NOT_ACTIVE = 4,
    RF_ERR_URGENT_UNAVAILABLE = 5,
    RF_ERR_URGENT_UNCONFIRMED = 6,
    RF_ERR_EVENTKIT = 7,
    RF_ERR_TIMEOUT = 8,
    RF_ERR_INTERNAL = 9,
} rf_status;

typedef enum {
    RF_AUTH_NOT_DETERMINED = 0,
    RF_AUTH_RESTRICTED = 1,
    RF_AUTH_DENIED = 2,
    RF_AUTH_FULL_ACCESS = 3,
    RF_AUTH_WRITE_ONLY = 4,
    RF_AUTH_UNKNOWN = 5,
} rf_auth_status;

typedef struct {
    char *id;
    char *title;
    char *due;
    char *notes;
} rf_reminder;

typedef struct {
    char *id;
    char *title;
    char *source_title;
    int64_t source_type;
} rf_calendar;

rf_auth_status rf_authorization_status(void);
rf_status rf_request_full_access(rf_auth_status *out_status);
rf_status rf_reminderkit_probe(char **out_missing_selectors);

rf_status rf_list_reminder_calendars(rf_calendar **out_items, size_t *out_count);
rf_status rf_list_incomplete_reminders(const char *calendar_id, rf_reminder **out_items, size_t *out_count);
rf_status rf_create_reminder(const char *calendar_id, const char *title, const char *due_rfc3339, const char *notes, char **out_id);
rf_status rf_update_reminder(const char *id, const char *title, const char *due_rfc3339, const char *notes);
rf_status rf_delete_reminder(const char *id);
rf_status rf_get_urgent(const char *id, bool *out_urgent);
rf_status rf_set_urgent(const char *id, bool urgent);

typedef struct rf_bonjour_registration rf_bonjour_registration;
typedef void (*rf_bonjour_callback)(int32_t status, const char *name, void *context);

rf_status rf_bonjour_register(uint32_t interface_index, uint16_t port, const char *service_name, const char *txt_path, const char *txt_version, rf_bonjour_callback callback, void *context, rf_bonjour_registration **out_registration);
rf_status rf_bonjour_deregister(rf_bonjour_registration *registration);

void rf_string_free(char *value);
void rf_reminders_free(rf_reminder *items, size_t count);
void rf_calendars_free(rf_calendar *items, size_t count);

#ifdef __cplusplus
}
#endif

#endif
