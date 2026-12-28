#import <EventKit/EventKit.h>
#include <dispatch/dispatch.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "include/reminders_ffi.h"
#include "reminderkit_shim.h"

static uint64_t const kRequestTimeoutNanoseconds = 120ull * NSEC_PER_SEC;
static uint64_t const kFetchTimeoutNanoseconds = 30ull * NSEC_PER_SEC;

static EKEventStore *rf_store(void) {
    static EKEventStore *store = nil;
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        store = [[EKEventStore alloc] init];
    });
    return store;
}

static NSString *rf_nsstring(const char *value) {
    if (!value) {
        return nil;
    }
    return [NSString stringWithUTF8String:value];
}

static rf_status rf_require_full_access(void) {
    return rf_authorization_status() == RF_AUTH_FULL_ACCESS ? RF_OK : RF_ERR_UNAUTHORIZED;
}

static bool rf_parse_digits(const char **cursor, int count, int *value) {
    int result = 0;
    const char *p = *cursor;
    for (int index = 0; index < count; index++) {
        if (p[index] < '0' || p[index] > '9') {
            return false;
        }
        result = result * 10 + (p[index] - '0');
    }
    *cursor = p + count;
    *value = result;
    return true;
}

static NSDateComponents *rf_parse_rfc3339(const char *text) {
    if (!text) {
        return nil;
    }
    const char *p = text;
    int year = 0;
    int month = 0;
    int day = 0;
    int hour = 0;
    int minute = 0;
    int second = 0;
    if (!rf_parse_digits(&p, 4, &year)) {
        return nil;
    }
    if (*p++ != '-') {
        return nil;
    }
    if (!rf_parse_digits(&p, 2, &month)) {
        return nil;
    }
    if (*p++ != '-') {
        return nil;
    }
    if (!rf_parse_digits(&p, 2, &day)) {
        return nil;
    }
    if (*p != 'T' && *p != 't') {
        return nil;
    }
    p++;
    if (!rf_parse_digits(&p, 2, &hour)) {
        return nil;
    }
    if (*p++ != ':') {
        return nil;
    }
    if (!rf_parse_digits(&p, 2, &minute)) {
        return nil;
    }
    if (*p++ != ':') {
        return nil;
    }
    if (!rf_parse_digits(&p, 2, &second)) {
        return nil;
    }
    int nanosecond = 0;
    if (*p == '.') {
        p++;
        int digits = 0;
        int scale = 100000000;
        while (*p >= '0' && *p <= '9') {
            if (digits < 9) {
                nanosecond += (*p - '0') * scale;
                scale /= 10;
            }
            digits++;
            p++;
        }
        if (digits == 0) {
            return nil;
        }
    }
    int offset_seconds = 0;
    if (*p == 'Z' || *p == 'z') {
        p++;
    } else if (*p == '+' || *p == '-') {
        int sign = *p == '-' ? -1 : 1;
        p++;
        int offset_hour = 0;
        int offset_minute = 0;
        if (!rf_parse_digits(&p, 2, &offset_hour)) {
            return nil;
        }
        if (*p++ != ':') {
            return nil;
        }
        if (!rf_parse_digits(&p, 2, &offset_minute)) {
            return nil;
        }
        if (offset_hour > 23 || offset_minute > 59) {
            return nil;
        }
        offset_seconds = sign * (offset_hour * 3600 + offset_minute * 60);
    } else {
        return nil;
    }
    if (*p != '\0') {
        return nil;
    }
    if (year < 1 || month < 1 || month > 12 || day < 1 || day > 31) {
        return nil;
    }
    if (hour > 23 || minute > 59 || second > 60) {
        return nil;
    }
    NSTimeZone *timezone = [NSTimeZone timeZoneForSecondsFromGMT:offset_seconds];
    NSCalendar *calendar = [[NSCalendar alloc] initWithCalendarIdentifier:NSCalendarIdentifierGregorian];
    calendar.timeZone = timezone;
    NSDateComponents *components = [[NSDateComponents alloc] init];
    components.calendar = calendar;
    components.timeZone = timezone;
    components.year = year;
    components.month = month;
    components.day = day;
    components.hour = hour;
    components.minute = minute;
    components.second = second;
    components.nanosecond = nanosecond;
    if (!components.validDate) {
        return nil;
    }
    return components;
}

static bool rf_components_have_time(NSDateComponents *components) {
    if (!components) {
        return false;
    }
    return components.year != NSDateComponentUndefined &&
        components.month != NSDateComponentUndefined &&
        components.day != NSDateComponentUndefined &&
        components.hour != NSDateComponentUndefined &&
        components.minute != NSDateComponentUndefined &&
        components.second != NSDateComponentUndefined;
}

static bool rf_format_components_rfc3339(NSDateComponents *components, char **out_text) {
    *out_text = NULL;
    if (!rf_components_have_time(components)) {
        return true;
    }
    NSTimeZone *timezone = components.timeZone;
    if (!timezone && components.calendar) {
        timezone = components.calendar.timeZone;
    }
    if (!timezone) {
        timezone = [NSTimeZone systemTimeZone];
    }
    if (!timezone) {
        timezone = [NSTimeZone timeZoneForSecondsFromGMT:0];
    }
    NSCalendar *calendar = components.calendar;
    if (!calendar) {
        calendar = [[NSCalendar alloc] initWithCalendarIdentifier:NSCalendarIdentifierGregorian];
        calendar.timeZone = timezone;
    }
    NSDate *date = [calendar dateFromComponents:components];
    NSInteger offset = date ? [timezone secondsFromGMTForDate:date] : [timezone secondsFromGMT];
    NSInteger nanosecond = components.nanosecond;
    if (nanosecond < 0 || nanosecond > 999999999) {
        nanosecond = 0;
    }
    char fraction[10];
    fraction[0] = '\0';
    if (nanosecond > 0) {
        snprintf(fraction, sizeof(fraction), "%09ld", (long)nanosecond);
        int length = 9;
        while (length > 0 && fraction[length - 1] == '0') {
            fraction[length - 1] = '\0';
            length--;
        }
    }
    char sign = offset < 0 ? '-' : '+';
    long long magnitude = offset < 0 ? -(long long)offset : (long long)offset;
    int offset_hour = (int)(magnitude / 3600);
    int offset_minute = (int)((magnitude % 3600) / 60);
    char buffer[64];
    int written = 0;
    if (nanosecond > 0) {
        written = snprintf(buffer, sizeof(buffer), "%04ld-%02ld-%02ldT%02ld:%02ld:%02ld.%s%c%02d:%02d",
            (long)components.year, (long)components.month, (long)components.day,
            (long)components.hour, (long)components.minute, (long)components.second,
            fraction, sign, offset_hour, offset_minute);
    } else {
        written = snprintf(buffer, sizeof(buffer), "%04ld-%02ld-%02ldT%02ld:%02ld:%02ld%c%02d:%02d",
            (long)components.year, (long)components.month, (long)components.day,
            (long)components.hour, (long)components.minute, (long)components.second,
            sign, offset_hour, offset_minute);
    }
    if (written <= 0 || (size_t)written >= sizeof(buffer)) {
        return false;
    }
    char *copy = strdup(buffer);
    if (!copy) {
        return false;
    }
    *out_text = copy;
    return true;
}

static bool rf_reminder_due_text(EKReminder *reminder, char **out_text) {
    *out_text = NULL;
    if (!rf_format_components_rfc3339(reminder.dueDateComponents, out_text)) {
        return false;
    }
    if (*out_text) {
        return true;
    }
    NSDate *absolute = nil;
    for (EKAlarm *alarm in reminder.alarms) {
        if (alarm.absoluteDate) {
            absolute = alarm.absoluteDate;
            break;
        }
    }
    if (!absolute) {
        return true;
    }
    NSTimeZone *utc = [NSTimeZone timeZoneForSecondsFromGMT:0];
    NSCalendar *calendar = [[NSCalendar alloc] initWithCalendarIdentifier:NSCalendarIdentifierGregorian];
    calendar.timeZone = utc;
    NSDateComponents *components = [calendar components:(NSCalendarUnitYear | NSCalendarUnitMonth | NSCalendarUnitDay | NSCalendarUnitHour | NSCalendarUnitMinute | NSCalendarUnitSecond | NSCalendarUnitNanosecond) fromDate:absolute];
    if (!components) {
        return true;
    }
    components.calendar = calendar;
    components.timeZone = utc;
    return rf_format_components_rfc3339(components, out_text);
}

static bool rf_copy_notes(NSString *notes, char **out_notes) {
    *out_notes = NULL;
    if (!notes) {
        return true;
    }
    const char *utf8 = notes.UTF8String;
    if (!utf8) {
        return false;
    }
    char *copy = strdup(utf8);
    if (!copy) {
        return false;
    }
    *out_notes = copy;
    return true;
}

rf_auth_status rf_authorization_status(void) {
    @autoreleasepool {
        @try {
            switch ([EKEventStore authorizationStatusForEntityType:EKEntityTypeReminder]) {
                case EKAuthorizationStatusNotDetermined:
                    return RF_AUTH_NOT_DETERMINED;
                case EKAuthorizationStatusRestricted:
                    return RF_AUTH_RESTRICTED;
                case EKAuthorizationStatusDenied:
                    return RF_AUTH_DENIED;
                case EKAuthorizationStatusFullAccess:
                    return RF_AUTH_FULL_ACCESS;
                case EKAuthorizationStatusWriteOnly:
                    return RF_AUTH_WRITE_ONLY;
                default:
                    return RF_AUTH_UNKNOWN;
            }
        } @catch (NSException *exception) {
            (void)exception;
            return RF_AUTH_UNKNOWN;
        }
    }
}

rf_status rf_request_full_access(rf_auth_status *out_status) {
    if (!out_status) {
        return RF_ERR_INVALID_ARGUMENT;
    }
    @autoreleasepool {
        rf_auth_status current = rf_authorization_status();
        if (current == RF_AUTH_FULL_ACCESS || current == RF_AUTH_DENIED || current == RF_AUTH_RESTRICTED) {
            *out_status = current;
            return RF_OK;
        }
        dispatch_semaphore_t semaphore = dispatch_semaphore_create(0);
        @try {
            @synchronized([EKEventStore class]) {
                EKEventStore *store = rf_store();
                [store requestFullAccessToRemindersWithCompletion:^(BOOL granted, NSError *error) {
                    (void)granted;
                    (void)error;
                    dispatch_semaphore_signal(semaphore);
                }];
                if (dispatch_semaphore_wait(semaphore, dispatch_time(DISPATCH_TIME_NOW, (int64_t)kRequestTimeoutNanoseconds)) != 0) {
                    *out_status = rf_authorization_status();
                    return RF_ERR_TIMEOUT;
                }
            }
        } @catch (NSException *exception) {
            (void)exception;
            *out_status = rf_authorization_status();
            return RF_ERR_INTERNAL;
        }
        *out_status = rf_authorization_status();
        return RF_OK;
    }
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
    rf_status auth = rf_require_full_access();
    if (auth != RF_OK) {
        return auth;
    }
    @autoreleasepool {
        @try {
            @synchronized([EKEventStore class]) {
                EKEventStore *store = rf_store();
                NSArray *calendars = [store calendarsForEntityType:EKEntityTypeReminder];
                if (calendars.count == 0) {
                    return RF_OK;
                }
                rf_calendar *items = calloc(calendars.count, sizeof(rf_calendar));
                if (!items) {
                    return RF_ERR_INTERNAL;
                }
                size_t index = 0;
                for (id entry in calendars) {
                    if (![entry isKindOfClass:[EKCalendar class]]) {
                        continue;
                    }
                    EKCalendar *calendar = (EKCalendar *)entry;
                    NSString *identifier = calendar.calendarIdentifier;
                    NSString *title = calendar.title ?: @"";
                    EKSource *source = calendar.source;
                    NSString *source_title = source.title ?: @"";
                    int64_t source_type = source ? (int64_t)source.sourceType : -1;
                    if (identifier.length == 0) {
                        continue;
                    }
                    char *id_copy = strdup(identifier.UTF8String ?: "");
                    char *title_copy = strdup(title.UTF8String ?: "");
                    char *source_title_copy = strdup(source_title.UTF8String ?: "");
                    if (!id_copy || !title_copy || !source_title_copy) {
                        free(id_copy);
                        free(title_copy);
                        free(source_title_copy);
                        rf_calendars_free(items, index);
                        return RF_ERR_INTERNAL;
                    }
                    items[index].id = id_copy;
                    items[index].title = title_copy;
                    items[index].source_title = source_title_copy;
                    items[index].source_type = source_type;
                    index++;
                }
                if (index == 0) {
                    free(items);
                    return RF_OK;
                }
                *out_items = items;
                *out_count = index;
                return RF_OK;
            }
        } @catch (NSException *exception) {
            (void)exception;
            return RF_ERR_INTERNAL;
        }
    }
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
    rf_status auth = rf_require_full_access();
    if (auth != RF_OK) {
        return auth;
    }
    @autoreleasepool {
        NSString *identifier = rf_nsstring(calendar_id);
        if (!identifier) {
            return RF_ERR_INVALID_ARGUMENT;
        }
        @try {
            @synchronized([EKEventStore class]) {
                EKEventStore *store = rf_store();
                EKCalendar *calendar = [store calendarWithIdentifier:identifier];
                if (!calendar) {
                    return RF_ERR_NOT_FOUND;
                }
                NSPredicate *predicate = [store predicateForIncompleteRemindersWithDueDateStarting:nil ending:nil calendars:@[calendar]];
                if (!predicate) {
                    return RF_ERR_INTERNAL;
                }
                dispatch_semaphore_t semaphore = dispatch_semaphore_create(0);
                __block NSArray *fetched = nil;
                id token = [store fetchRemindersMatchingPredicate:predicate completion:^(NSArray *reminders) {
                    fetched = reminders;
                    dispatch_semaphore_signal(semaphore);
                }];
                if (dispatch_semaphore_wait(semaphore, dispatch_time(DISPATCH_TIME_NOW, (int64_t)kFetchTimeoutNanoseconds)) != 0) {
                    if (token) {
                        [store cancelFetchRequest:token];
                    }
                    return RF_ERR_TIMEOUT;
                }
                NSArray *reminders = fetched ?: @[];
                size_t count = 0;
                for (id entry in reminders) {
                    if (![entry isKindOfClass:[EKReminder class]]) {
                        continue;
                    }
                    EKReminder *reminder = (EKReminder *)entry;
                    if (reminder.calendarItemIdentifier.length > 0) {
                        count++;
                    }
                }
                if (count == 0) {
                    return RF_OK;
                }
                rf_reminder *items = calloc(count, sizeof(rf_reminder));
                if (!items) {
                    return RF_ERR_INTERNAL;
                }
                size_t index = 0;
                for (id entry in reminders) {
                    if (![entry isKindOfClass:[EKReminder class]]) {
                        continue;
                    }
                    EKReminder *reminder = (EKReminder *)entry;
                    NSString *reminder_id = reminder.calendarItemIdentifier;
                    if (reminder_id.length == 0) {
                        continue;
                    }
                    NSString *title = reminder.title ?: @"";
                    char *id_copy = strdup(reminder_id.UTF8String ?: "");
                    char *title_copy = strdup(title.UTF8String ?: "");
                    char *due_copy = NULL;
                    char *notes_copy = NULL;
                    bool due_ok = rf_reminder_due_text(reminder, &due_copy);
                    bool notes_ok = rf_copy_notes(reminder.notes, &notes_copy);
                    if (!id_copy || !title_copy || !due_ok || !notes_ok) {
                        free(id_copy);
                        free(title_copy);
                        free(due_copy);
                        free(notes_copy);
                        rf_reminders_free(items, index);
                        return RF_ERR_INTERNAL;
                    }
                    items[index].id = id_copy;
                    items[index].title = title_copy;
                    items[index].due = due_copy;
                    items[index].notes = notes_copy;
                    index++;
                }
                *out_items = items;
                *out_count = index;
                return RF_OK;
            }
        } @catch (NSException *exception) {
            (void)exception;
            return RF_ERR_INTERNAL;
        }
    }
}

rf_status rf_create_reminder(const char *calendar_id, const char *title, const char *due_rfc3339, const char *notes, char **out_id) {
    if (!out_id) {
        return RF_ERR_INVALID_ARGUMENT;
    }
    *out_id = NULL;
    if (!calendar_id || calendar_id[0] == '\0' || !title || title[0] == '\0' || !due_rfc3339 || due_rfc3339[0] == '\0') {
        return RF_ERR_INVALID_ARGUMENT;
    }
    rf_status auth = rf_require_full_access();
    if (auth != RF_OK) {
        return auth;
    }
    @autoreleasepool {
        NSString *calendar_identifier = rf_nsstring(calendar_id);
        NSString *title_string = rf_nsstring(title);
        NSString *notes_string = rf_nsstring(notes);
        if (!calendar_identifier || !title_string || (notes && !notes_string)) {
            return RF_ERR_INVALID_ARGUMENT;
        }
        NSDateComponents *due_components = rf_parse_rfc3339(due_rfc3339);
        if (!due_components) {
            return RF_ERR_INVALID_ARGUMENT;
        }
        NSDate *due_date = due_components.date;
        if (!due_date) {
            return RF_ERR_INVALID_ARGUMENT;
        }
        @try {
            @synchronized([EKEventStore class]) {
                EKEventStore *store = rf_store();
                EKCalendar *calendar = [store calendarWithIdentifier:calendar_identifier];
                if (!calendar) {
                    return RF_ERR_NOT_FOUND;
                }
                EKReminder *reminder = [EKReminder reminderWithEventStore:store];
                if (!reminder) {
                    return RF_ERR_INTERNAL;
                }
                reminder.calendar = calendar;
                reminder.title = title_string;
                reminder.notes = notes_string;
                reminder.dueDateComponents = due_components;
                [reminder addAlarm:[EKAlarm alarmWithAbsoluteDate:due_date]];
                NSError *error = nil;
                if (![store saveReminder:reminder commit:YES error:&error]) {
                    return RF_ERR_EVENTKIT;
                }
                NSString *identifier = reminder.calendarItemIdentifier;
                if (identifier.length == 0) {
                    return RF_ERR_INTERNAL;
                }
                char *copy = strdup(identifier.UTF8String ?: "");
                if (!copy) {
                    [store removeReminder:reminder commit:YES error:&error];
                    return RF_ERR_INTERNAL;
                }
                *out_id = copy;
                return RF_OK;
            }
        } @catch (NSException *exception) {
            (void)exception;
            return RF_ERR_INTERNAL;
        }
    }
}

rf_status rf_update_reminder(const char *id, const char *title, const char *due_rfc3339, const char *notes) {
    if (!id || id[0] == '\0' || !title || title[0] == '\0' || !due_rfc3339 || due_rfc3339[0] == '\0') {
        return RF_ERR_INVALID_ARGUMENT;
    }
    rf_status auth = rf_require_full_access();
    if (auth != RF_OK) {
        return auth;
    }
    @autoreleasepool {
        NSString *identifier = rf_nsstring(id);
        NSString *title_string = rf_nsstring(title);
        NSString *notes_string = rf_nsstring(notes);
        if (!identifier || !title_string || (notes && !notes_string)) {
            return RF_ERR_INVALID_ARGUMENT;
        }
        NSDateComponents *due_components = rf_parse_rfc3339(due_rfc3339);
        if (!due_components) {
            return RF_ERR_INVALID_ARGUMENT;
        }
        NSDate *due_date = due_components.date;
        if (!due_date) {
            return RF_ERR_INVALID_ARGUMENT;
        }
        @try {
            @synchronized([EKEventStore class]) {
                EKEventStore *store = rf_store();
                EKCalendarItem *item = [store calendarItemWithIdentifier:identifier];
                if (!item || ![item isKindOfClass:[EKReminder class]]) {
                    return RF_ERR_NOT_FOUND;
                }
                EKReminder *reminder = (EKReminder *)item;
                if (reminder.completed) {
                    return RF_ERR_NOT_ACTIVE;
                }
                reminder.title = title_string;
                reminder.notes = notes_string;
                reminder.dueDateComponents = due_components;
                NSArray *existing_alarms = [reminder.alarms copy];
                for (EKAlarm *alarm in existing_alarms) {
                    if (alarm.absoluteDate) {
                        [reminder removeAlarm:alarm];
                    }
                }
                [reminder addAlarm:[EKAlarm alarmWithAbsoluteDate:due_date]];
                NSError *error = nil;
                if (![store saveReminder:reminder commit:YES error:&error]) {
                    return RF_ERR_EVENTKIT;
                }
                return RF_OK;
            }
        } @catch (NSException *exception) {
            (void)exception;
            return RF_ERR_INTERNAL;
        }
    }
}

rf_status rf_delete_reminder(const char *id) {
    if (!id || id[0] == '\0') {
        return RF_ERR_INVALID_ARGUMENT;
    }
    rf_status auth = rf_require_full_access();
    if (auth != RF_OK) {
        return auth;
    }
    @autoreleasepool {
        NSString *identifier = rf_nsstring(id);
        if (!identifier) {
            return RF_ERR_INVALID_ARGUMENT;
        }
        @try {
            @synchronized([EKEventStore class]) {
                EKEventStore *store = rf_store();
                EKCalendarItem *item = [store calendarItemWithIdentifier:identifier];
                if (!item || ![item isKindOfClass:[EKReminder class]]) {
                    return RF_ERR_NOT_FOUND;
                }
                EKReminder *reminder = (EKReminder *)item;
                if (reminder.completed) {
                    return RF_ERR_NOT_ACTIVE;
                }
                NSError *error = nil;
                if (![store removeReminder:reminder commit:YES error:&error]) {
                    return RF_ERR_EVENTKIT;
                }
                return RF_OK;
            }
        } @catch (NSException *exception) {
            (void)exception;
            return RF_ERR_INTERNAL;
        }
    }
}

rf_status rf_get_urgent(const char *id, bool *out_urgent) {
    if (!id || id[0] == '\0' || !out_urgent) {
        return RF_ERR_INVALID_ARGUMENT;
    }
    rf_status auth = rf_require_full_access();
    if (auth != RF_OK) {
        return auth;
    }
    @autoreleasepool {
        @synchronized([EKEventStore class]) {
            return rf_reminderkit_get_urgent(id, out_urgent);
        }
    }
}

rf_status rf_set_urgent(const char *id, bool urgent) {
    if (!id || id[0] == '\0') {
        return RF_ERR_INVALID_ARGUMENT;
    }
    rf_status auth = rf_require_full_access();
    if (auth != RF_OK) {
        return auth;
    }
    @autoreleasepool {
        @synchronized([EKEventStore class]) {
            return rf_reminderkit_set_urgent(id, urgent);
        }
    }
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
