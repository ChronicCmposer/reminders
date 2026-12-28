#include <stdbool.h>
#include <stddef.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "include/reminders_ffi.h"

static int g_failures = 0;

static void expect_true(bool condition, const char *message, int line) {
    if (!condition) {
        fprintf(stderr, "stub_test:%d: %s\n", line, message);
        g_failures++;
    }
}

#define EXPECT(condition, message) expect_true((condition), (message), __LINE__)

static bool string_equals(const char *actual, const char *expected) {
    if (!actual || !expected) {
        return actual == expected;
    }
    return strcmp(actual, expected) == 0;
}

static void test_preflight(void) {
    EXPECT(rf_authorization_status() == RF_AUTH_FULL_ACCESS, "authorization is full access");
    rf_auth_status status = RF_AUTH_NOT_DETERMINED;
    EXPECT(rf_request_full_access(&status) == RF_OK, "request full access succeeds");
    EXPECT(status == RF_AUTH_FULL_ACCESS, "request reports full access");
    EXPECT(rf_request_full_access(NULL) == RF_ERR_INVALID_ARGUMENT, "request rejects null status");
    char *missing = NULL;
    EXPECT(rf_reminderkit_probe(&missing) == RF_OK, "reminderkit probe succeeds");
    EXPECT(missing != NULL && strcmp(missing, "") == 0, "probe lists no missing selectors");
    rf_string_free(missing);
    EXPECT(rf_reminderkit_probe(NULL) == RF_ERR_INVALID_ARGUMENT, "probe rejects null output");
}

static void test_calendars(void) {
    rf_calendar *calendars = NULL;
    size_t count = 0;
    EXPECT(rf_list_reminder_calendars(&calendars, &count) == RF_OK, "calendar list succeeds");
    EXPECT(count == 1, "stub has one calendar");
    if (count == 1) {
        EXPECT(string_equals(calendars[0].id, "stub-calendar"), "calendar id is deterministic");
        EXPECT(string_equals(calendars[0].title, "Reminders"), "calendar title is seeded");
        EXPECT(string_equals(calendars[0].source_title, "iCloud"), "calendar source title is seeded");
        EXPECT(calendars[0].source_type == 2, "calendar source type is seeded");
    }
    rf_calendars_free(calendars, count);
    EXPECT(rf_list_reminder_calendars(NULL, &count) == RF_ERR_INVALID_ARGUMENT, "calendar list rejects null output");
    EXPECT(rf_list_reminder_calendars(&calendars, NULL) == RF_ERR_INVALID_ARGUMENT, "calendar list rejects null count");
    rf_calendars_free(NULL, 0);
}

static void test_lifecycle(void) {
    rf_reminder *items = NULL;
    size_t count = 99;
    EXPECT(rf_list_incomplete_reminders("stub-calendar", &items, &count) == RF_OK, "empty list succeeds");
    EXPECT(items == NULL && count == 0, "empty list has no items");
    rf_reminders_free(items, count);
    EXPECT(rf_list_incomplete_reminders("missing-calendar", &items, &count) == RF_ERR_NOT_FOUND, "unknown calendar is not found");
    char *first_id = NULL;
    EXPECT(rf_create_reminder("stub-calendar", "Call dentist", "2030-01-02T03:04:05+02:00", "bring card", &first_id) == RF_OK, "create succeeds");
    EXPECT(string_equals(first_id, "stub-reminder-000001"), "first id is deterministic");
    char *second_id = NULL;
    EXPECT(rf_create_reminder("stub-calendar", "Buy milk", "2030-01-03T04:05:06Z", NULL, &second_id) == RF_OK, "second create succeeds");
    EXPECT(string_equals(second_id, "stub-reminder-000002"), "second id is deterministic");
    EXPECT(rf_list_incomplete_reminders("stub-calendar", &items, &count) == RF_OK, "list returns created reminders");
    EXPECT(count == 2, "list has two reminders");
    if (count == 2) {
        EXPECT(string_equals(items[0].id, first_id), "list preserves creation order");
        EXPECT(string_equals(items[0].title, "Call dentist"), "first title is stored");
        EXPECT(string_equals(items[0].due, "2030-01-02T03:04:05+02:00"), "first due is stored");
        EXPECT(string_equals(items[0].notes, "bring card"), "first notes are stored");
        EXPECT(string_equals(items[1].id, second_id), "second id is listed");
        EXPECT(string_equals(items[1].title, "Buy milk"), "second title is stored");
        EXPECT(items[1].notes == NULL, "absent notes are null");
    }
    rf_reminders_free(items, count);
    EXPECT(rf_update_reminder(first_id, "Call dentist early", "2031-02-03T04:05:06-05:30", NULL) == RF_OK, "update succeeds");
    items = NULL;
    count = 0;
    EXPECT(rf_list_incomplete_reminders("stub-calendar", &items, &count) == RF_OK, "list after update succeeds");
    EXPECT(count == 2, "update keeps two reminders");
    if (count == 2) {
        EXPECT(string_equals(items[0].title, "Call dentist early"), "updated title is stored");
        EXPECT(string_equals(items[0].due, "2031-02-03T04:05:06-05:30"), "updated due is stored");
        EXPECT(items[0].notes == NULL, "null notes clear the value");
    }
    rf_reminders_free(items, count);
    EXPECT(rf_delete_reminder(first_id) == RF_OK, "delete succeeds");
    EXPECT(rf_delete_reminder(second_id) == RF_OK, "second delete succeeds");
    items = NULL;
    count = 5;
    EXPECT(rf_list_incomplete_reminders("stub-calendar", &items, &count) == RF_OK, "list after delete succeeds");
    EXPECT(items == NULL && count == 0, "list is empty after deletes");
    rf_reminders_free(items, count);
    rf_string_free(first_id);
    rf_string_free(second_id);
}

static void test_urgent(void) {
    char *id = NULL;
    EXPECT(rf_create_reminder("stub-calendar", "Urgent test", "2030-04-05T06:07:08Z", NULL, &id) == RF_OK, "urgent fixture created");
    bool urgent = true;
    EXPECT(rf_get_urgent(id, &urgent) == RF_OK, "urgent read succeeds");
    EXPECT(!urgent, "urgent starts false");
    EXPECT(rf_set_urgent(id, true) == RF_OK, "urgent set true succeeds");
    EXPECT(rf_get_urgent(id, &urgent) == RF_OK, "urgent readback succeeds");
    EXPECT(urgent, "urgent readback is true");
    EXPECT(rf_set_urgent(id, false) == RF_OK, "urgent set false succeeds");
    EXPECT(rf_get_urgent(id, &urgent) == RF_OK, "urgent readback false succeeds");
    EXPECT(!urgent, "urgent readback is false");
    EXPECT(rf_get_urgent("stub-reminder-999999", &urgent) == RF_ERR_NOT_FOUND, "urgent read of unknown id fails");
    EXPECT(rf_set_urgent("stub-reminder-999999", true) == RF_ERR_NOT_FOUND, "urgent set of unknown id fails");
    EXPECT(rf_delete_reminder(id) == RF_OK, "urgent fixture deleted");
    EXPECT(rf_get_urgent(id, &urgent) == RF_ERR_NOT_FOUND, "urgent read after delete fails");
    rf_string_free(id);
}

static void test_arguments(void) {
    char *id = NULL;
    EXPECT(rf_create_reminder(NULL, "Title", "2030-01-01T00:00:00Z", NULL, &id) == RF_ERR_INVALID_ARGUMENT, "create rejects null calendar");
    EXPECT(id == NULL, "rejected create clears the id");
    EXPECT(rf_create_reminder("stub-calendar", NULL, "2030-01-01T00:00:00Z", NULL, &id) == RF_ERR_INVALID_ARGUMENT, "create rejects null title");
    EXPECT(rf_create_reminder("stub-calendar", "Title", NULL, NULL, &id) == RF_ERR_INVALID_ARGUMENT, "create rejects null due");
    EXPECT(rf_create_reminder("stub-calendar", "Title", "2030-01-01T00:00:00Z", NULL, NULL) == RF_ERR_INVALID_ARGUMENT, "create rejects null output");
    EXPECT(rf_create_reminder("missing-calendar", "Title", "2030-01-01T00:00:00Z", NULL, &id) == RF_ERR_NOT_FOUND, "create rejects unknown calendar");
    EXPECT(rf_update_reminder(NULL, "Title", "2030-01-01T00:00:00Z", NULL) == RF_ERR_INVALID_ARGUMENT, "update rejects null id");
    EXPECT(rf_update_reminder("stub-reminder-999999", "Title", "2030-01-01T00:00:00Z", NULL) == RF_ERR_NOT_FOUND, "update rejects unknown id");
    EXPECT(rf_delete_reminder(NULL) == RF_ERR_INVALID_ARGUMENT, "delete rejects null id");
    EXPECT(rf_delete_reminder("stub-reminder-999999") == RF_ERR_NOT_FOUND, "delete rejects unknown id");
    bool urgent = false;
    EXPECT(rf_get_urgent(NULL, &urgent) == RF_ERR_INVALID_ARGUMENT, "get urgent rejects null id");
    EXPECT(rf_set_urgent(NULL, true) == RF_ERR_INVALID_ARGUMENT, "set urgent rejects null id");
    EXPECT(rf_list_incomplete_reminders(NULL, NULL, NULL) == RF_ERR_INVALID_ARGUMENT, "list rejects null arguments");
    rf_string_free(NULL);
    rf_reminders_free(NULL, 0);
    rf_calendars_free(NULL, 0);
}

typedef struct {
    int calls;
    int32_t status;
    char name[64];
} bonjour_capture;

static void capture_bonjour(int32_t status, const char *name, void *context) {
    bonjour_capture *capture = (bonjour_capture *)context;
    capture->calls++;
    capture->status = status;
    const char *source = name ? name : "";
    size_t length = strlen(source);
    if (length >= sizeof(capture->name)) {
        length = sizeof(capture->name) - 1;
    }
    memcpy(capture->name, source, length);
    capture->name[length] = '\0';
}

static void test_bonjour(void) {
    bonjour_capture capture = {0, -2, ""};
    rf_bonjour_registration *registration = NULL;
    EXPECT(rf_bonjour_register(28, 47222, "Reminders Bridge", "/mcp", "1", capture_bonjour, &capture, &registration) == RF_OK, "bonjour register succeeds");
    EXPECT(registration != NULL, "bonjour register returns a handle");
    EXPECT(capture.calls == 1, "bonjour callback is invoked once");
    EXPECT(capture.status == 0, "bonjour callback reports success");
    EXPECT(string_equals(capture.name, "Reminders Bridge"), "bonjour callback reports the service name");
    EXPECT(rf_bonjour_deregister(registration) == RF_OK, "bonjour deregister succeeds");
    EXPECT(rf_bonjour_deregister(NULL) == RF_ERR_INVALID_ARGUMENT, "bonjour deregister rejects null");
    rf_bonjour_registration *rejected = (rf_bonjour_registration *)0x1;
    EXPECT(rf_bonjour_register(0, 47222, "Reminders Bridge", "/mcp", "1", capture_bonjour, &capture, &rejected) == RF_ERR_INVALID_ARGUMENT, "bonjour register rejects interface index zero");
    EXPECT(rejected == NULL, "rejected bonjour register clears the handle");
    EXPECT(rf_bonjour_register(28, 0, "Reminders Bridge", "/mcp", "1", capture_bonjour, &capture, &rejected) == RF_ERR_INVALID_ARGUMENT, "bonjour register rejects port zero");
    EXPECT(rf_bonjour_register(28, 47222, NULL, "/mcp", "1", capture_bonjour, &capture, &rejected) == RF_ERR_INVALID_ARGUMENT, "bonjour register rejects null service name");
    EXPECT(rf_bonjour_register(28, 47222, "Reminders Bridge", "", "1", capture_bonjour, &capture, &rejected) == RF_ERR_INVALID_ARGUMENT, "bonjour register rejects empty txt path");
    EXPECT(rf_bonjour_register(28, 47222, "Reminders Bridge", "/mcp", "1", NULL, &capture, &rejected) == RF_ERR_INVALID_ARGUMENT, "bonjour register rejects null callback");
    EXPECT(rf_bonjour_register(28, 47222, "Reminders Bridge", "/mcp", "1", capture_bonjour, &capture, NULL) == RF_ERR_INVALID_ARGUMENT, "bonjour register rejects null output");
    char long_version[260];
    memset(long_version, '9', sizeof(long_version) - 1);
    long_version[sizeof(long_version) - 1] = '\0';
    EXPECT(rf_bonjour_register(28, 47222, "Reminders Bridge", "/mcp", long_version, capture_bonjour, &capture, &rejected) == RF_ERR_INVALID_ARGUMENT, "bonjour register rejects overlong txt value");
}

int main(void) {
    test_preflight();
    test_calendars();
    test_lifecycle();
    test_urgent();
    test_arguments();
    test_bonjour();
    if (g_failures != 0) {
        fprintf(stderr, "stub_test: %d failure(s)\n", g_failures);
        return 1;
    }
    printf("stub_test: all checks passed\n");
    return 0;
}
