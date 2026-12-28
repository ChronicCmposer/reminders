#include <pthread.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "include/reminders_ffi.h"

typedef struct {
    char *id;
    char *calendar_id;
    char *title;
    char *due;
    char *notes;
    bool urgent;
} stub_reminder;

static const char *const kStubCalendarId = "stub-calendar";
static const char *const kStubCalendarTitle = "Reminders";
static const char *const kStubSourceTitle = "iCloud";
static const int64_t kStubSourceType = 2;

static pthread_mutex_t g_mutex = PTHREAD_MUTEX_INITIALIZER;
static stub_reminder *g_reminders = NULL;
static size_t g_count = 0;
static size_t g_capacity = 0;
static unsigned long long g_next_id = 1;

static void stub_free_fields(stub_reminder *reminder) {
    free(reminder->id);
    free(reminder->calendar_id);
    free(reminder->title);
    free(reminder->due);
    free(reminder->notes);
    reminder->id = NULL;
    reminder->calendar_id = NULL;
    reminder->title = NULL;
    reminder->due = NULL;
    reminder->notes = NULL;
}

static size_t stub_find_index(const char *id) {
    for (size_t index = 0; index < g_count; index++) {
        if (strcmp(g_reminders[index].id, id) == 0) {
            return index;
        }
    }
    return g_count;
}

static bool stub_append(const char *calendar_id, const char *title, const char *due, const char *notes, char **out_id) {
    char id_buffer[64];
    snprintf(id_buffer, sizeof(id_buffer), "stub-reminder-%06llu", g_next_id);
    char *stored_id = strdup(id_buffer);
    char *caller_id = strdup(id_buffer);
    char *calendar_copy = strdup(calendar_id);
    char *title_copy = strdup(title);
    char *due_copy = strdup(due);
    char *notes_copy = notes ? strdup(notes) : NULL;
    if (!stored_id || !caller_id || !calendar_copy || !title_copy || !due_copy || (notes && !notes_copy)) {
        free(stored_id);
        free(caller_id);
        free(calendar_copy);
        free(title_copy);
        free(due_copy);
        free(notes_copy);
        return false;
    }
    if (g_count == g_capacity) {
        size_t new_capacity = g_capacity == 0 ? 8 : g_capacity * 2;
        stub_reminder *grown = realloc(g_reminders, new_capacity * sizeof(stub_reminder));
        if (!grown) {
            free(stored_id);
            free(caller_id);
            free(calendar_copy);
            free(title_copy);
            free(due_copy);
            free(notes_copy);
            return false;
        }
        g_reminders = grown;
        g_capacity = new_capacity;
    }
    stub_reminder *reminder = &g_reminders[g_count];
    reminder->id = stored_id;
    reminder->calendar_id = calendar_copy;
    reminder->title = title_copy;
    reminder->due = due_copy;
    reminder->notes = notes_copy;
    reminder->urgent = false;
    g_count++;
    g_next_id++;
    *out_id = caller_id;
    return true;
}

rf_auth_status rf_authorization_status(void) {
    return RF_AUTH_FULL_ACCESS;
}

rf_status rf_request_full_access(rf_auth_status *out_status) {
    if (!out_status) {
        return RF_ERR_INVALID_ARGUMENT;
    }
    *out_status = RF_AUTH_FULL_ACCESS;
    return RF_OK;
}

rf_status rf_reminderkit_probe(char **out_missing_selectors) {
    if (!out_missing_selectors) {
        return RF_ERR_INVALID_ARGUMENT;
    }
    *out_missing_selectors = NULL;
    char *copy = strdup("");
    if (!copy) {
        return RF_ERR_INTERNAL;
    }
    *out_missing_selectors = copy;
    return RF_OK;
}

rf_status rf_list_reminder_calendars(rf_calendar **out_items, size_t *out_count) {
    if (!out_items || !out_count) {
        if (out_items) {
            *out_items = NULL;
        }
        if (out_count) {
            *out_count = 0;
        }
        return RF_ERR_INVALID_ARGUMENT;
    }
    *out_items = NULL;
    *out_count = 0;
    rf_calendar *items = calloc(1, sizeof(rf_calendar));
    if (!items) {
        return RF_ERR_INTERNAL;
    }
    items[0].id = strdup(kStubCalendarId);
    items[0].title = strdup(kStubCalendarTitle);
    items[0].source_title = strdup(kStubSourceTitle);
    items[0].source_type = kStubSourceType;
    if (!items[0].id || !items[0].title || !items[0].source_title) {
        rf_calendars_free(items, 1);
        return RF_ERR_INTERNAL;
    }
    *out_items = items;
    *out_count = 1;
    return RF_OK;
}

rf_status rf_list_incomplete_reminders(const char *calendar_id, rf_reminder **out_items, size_t *out_count) {
    if (!out_items || !out_count) {
        if (out_items) {
            *out_items = NULL;
        }
        if (out_count) {
            *out_count = 0;
        }
        return RF_ERR_INVALID_ARGUMENT;
    }
    *out_items = NULL;
    *out_count = 0;
    if (!calendar_id || calendar_id[0] == '\0') {
        return RF_ERR_INVALID_ARGUMENT;
    }
    pthread_mutex_lock(&g_mutex);
    rf_status status = RF_OK;
    if (strcmp(calendar_id, kStubCalendarId) != 0) {
        status = RF_ERR_NOT_FOUND;
    } else if (g_count > 0) {
        size_t matching = 0;
        for (size_t index = 0; index < g_count; index++) {
            if (strcmp(g_reminders[index].calendar_id, calendar_id) == 0) {
                matching++;
            }
        }
        if (matching > 0) {
            rf_reminder *items = calloc(matching, sizeof(rf_reminder));
            if (!items) {
                status = RF_ERR_INTERNAL;
            } else {
                size_t output_index = 0;
                for (size_t index = 0; index < g_count; index++) {
                    stub_reminder *reminder = &g_reminders[index];
                    if (strcmp(reminder->calendar_id, calendar_id) != 0) {
                        continue;
                    }
                    char *id_copy = strdup(reminder->id);
                    char *title_copy = strdup(reminder->title);
                    char *due_copy = strdup(reminder->due);
                    char *notes_copy = reminder->notes ? strdup(reminder->notes) : NULL;
                    if (!id_copy || !title_copy || !due_copy || (reminder->notes && !notes_copy)) {
                        free(id_copy);
                        free(title_copy);
                        free(due_copy);
                        free(notes_copy);
                        rf_reminders_free(items, output_index);
                        status = RF_ERR_INTERNAL;
                        break;
                    }
                    items[output_index].id = id_copy;
                    items[output_index].title = title_copy;
                    items[output_index].due = due_copy;
                    items[output_index].notes = notes_copy;
                    output_index++;
                }
                if (status == RF_OK) {
                    *out_items = items;
                    *out_count = matching;
                }
            }
        }
    }
    pthread_mutex_unlock(&g_mutex);
    return status;
}

rf_status rf_create_reminder(const char *calendar_id, const char *title, const char *due_rfc3339, const char *notes, char **out_id) {
    if (!out_id) {
        return RF_ERR_INVALID_ARGUMENT;
    }
    *out_id = NULL;
    if (!calendar_id || calendar_id[0] == '\0' || !title || title[0] == '\0' || !due_rfc3339 || due_rfc3339[0] == '\0') {
        return RF_ERR_INVALID_ARGUMENT;
    }
    pthread_mutex_lock(&g_mutex);
    rf_status status = RF_OK;
    if (strcmp(calendar_id, kStubCalendarId) != 0) {
        status = RF_ERR_NOT_FOUND;
    } else if (!stub_append(calendar_id, title, due_rfc3339, notes, out_id)) {
        status = RF_ERR_INTERNAL;
    }
    pthread_mutex_unlock(&g_mutex);
    return status;
}

rf_status rf_update_reminder(const char *id, const char *title, const char *due_rfc3339, const char *notes) {
    if (!id || id[0] == '\0' || !title || title[0] == '\0' || !due_rfc3339 || due_rfc3339[0] == '\0') {
        return RF_ERR_INVALID_ARGUMENT;
    }
    pthread_mutex_lock(&g_mutex);
    rf_status status = RF_OK;
    size_t index = stub_find_index(id);
    if (index == g_count) {
        status = RF_ERR_NOT_FOUND;
    } else {
        char *title_copy = strdup(title);
        char *due_copy = strdup(due_rfc3339);
        char *notes_copy = notes ? strdup(notes) : NULL;
        if (!title_copy || !due_copy || (notes && !notes_copy)) {
            free(title_copy);
            free(due_copy);
            free(notes_copy);
            status = RF_ERR_INTERNAL;
        } else {
            stub_reminder *reminder = &g_reminders[index];
            free(reminder->title);
            free(reminder->due);
            free(reminder->notes);
            reminder->title = title_copy;
            reminder->due = due_copy;
            reminder->notes = notes_copy;
        }
    }
    pthread_mutex_unlock(&g_mutex);
    return status;
}

rf_status rf_delete_reminder(const char *id) {
    if (!id || id[0] == '\0') {
        return RF_ERR_INVALID_ARGUMENT;
    }
    pthread_mutex_lock(&g_mutex);
    rf_status status = RF_OK;
    size_t index = stub_find_index(id);
    if (index == g_count) {
        status = RF_ERR_NOT_FOUND;
    } else {
        stub_free_fields(&g_reminders[index]);
        if (index + 1 < g_count) {
            memmove(&g_reminders[index], &g_reminders[index + 1], (g_count - index - 1) * sizeof(stub_reminder));
        }
        g_count--;
        if (g_count == 0) {
            free(g_reminders);
            g_reminders = NULL;
            g_capacity = 0;
        }
    }
    pthread_mutex_unlock(&g_mutex);
    return status;
}

rf_status rf_get_urgent(const char *id, bool *out_urgent) {
    if (!id || id[0] == '\0' || !out_urgent) {
        return RF_ERR_INVALID_ARGUMENT;
    }
    pthread_mutex_lock(&g_mutex);
    rf_status status = RF_OK;
    size_t index = stub_find_index(id);
    if (index == g_count) {
        status = RF_ERR_NOT_FOUND;
    } else {
        *out_urgent = g_reminders[index].urgent;
    }
    pthread_mutex_unlock(&g_mutex);
    return status;
}

rf_status rf_set_urgent(const char *id, bool urgent) {
    if (!id || id[0] == '\0') {
        return RF_ERR_INVALID_ARGUMENT;
    }
    pthread_mutex_lock(&g_mutex);
    rf_status status = RF_OK;
    size_t index = stub_find_index(id);
    if (index == g_count) {
        status = RF_ERR_NOT_FOUND;
    } else {
        g_reminders[index].urgent = urgent;
    }
    pthread_mutex_unlock(&g_mutex);
    return status;
}

struct rf_bonjour_registration {
    rf_bonjour_callback callback;
    void *context;
};

rf_status rf_bonjour_register(uint32_t interface_index, uint16_t port, const char *service_name, const char *txt_path, const char *txt_version, rf_bonjour_callback callback, void *context, rf_bonjour_registration **out_registration) {
    if (!out_registration) {
        return RF_ERR_INVALID_ARGUMENT;
    }
    *out_registration = NULL;
    if (interface_index == 0 || port == 0 || !service_name || service_name[0] == '\0' || !txt_path || txt_path[0] == '\0' || !txt_version || txt_version[0] == '\0' || !callback) {
        return RF_ERR_INVALID_ARGUMENT;
    }
    if (strlen(txt_path) + 5 > 255 || strlen(txt_version) + 2 > 255) {
        return RF_ERR_INVALID_ARGUMENT;
    }
    rf_bonjour_registration *registration = calloc(1, sizeof(rf_bonjour_registration));
    if (!registration) {
        return RF_ERR_INTERNAL;
    }
    registration->callback = callback;
    registration->context = context;
    callback(0, service_name, context);
    *out_registration = registration;
    return RF_OK;
}

rf_status rf_bonjour_deregister(rf_bonjour_registration *registration) {
    if (!registration) {
        return RF_ERR_INVALID_ARGUMENT;
    }
    free(registration);
    return RF_OK;
}

void rf_string_free(char *value) {
    free(value);
}

void rf_reminders_free(rf_reminder *items, size_t count) {
    if (!items) {
        return;
    }
    for (size_t index = 0; index < count; index++) {
        free(items[index].id);
        free(items[index].title);
        free(items[index].due);
        free(items[index].notes);
    }
    free(items);
}

void rf_calendars_free(rf_calendar *items, size_t count) {
    if (!items) {
        return;
    }
    for (size_t index = 0; index < count; index++) {
        free(items[index].id);
        free(items[index].title);
        free(items[index].source_title);
    }
    free(items);
}
