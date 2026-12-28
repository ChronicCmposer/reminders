#import <Foundation/Foundation.h>
#include <dlfcn.h>
#include <dispatch/dispatch.h>
#include <objc/runtime.h>
#include <stdlib.h>
#include <string.h>
#include "include/reminders_ffi.h"
#include "reminderkit_shim.h"

@interface NSObject (RFReminderKit)
+ (id)objectIDWithURL:(NSURL *)url;
- (id)initWithStore:(id)store;
- (id)fetchReminderWithObjectID:(id)objectID error:(NSError **)error;
- (id)updateReminder:(id)reminder;
- (BOOL)saveSynchronouslyWithError:(NSError **)error;
- (id)urgentAlarmContext;
- (BOOL)isUrgentStateEnabledForCurrentUser;
- (void)setIsUrgentStateEnabledForCurrentUser:(BOOL)value;
@end

static const char *const kReminderKitPath = "/System/Library/PrivateFrameworks/ReminderKit.framework/ReminderKit";
static void *g_reminderkit_handle = NULL;
static dispatch_once_t g_reminderkit_once;

static void rf_reminderkit_load(void) {
    g_reminderkit_handle = dlopen(kReminderKitPath, RTLD_NOW);
}

static Class rf_class(const char *name) {
    dispatch_once(&g_reminderkit_once, ^{
        rf_reminderkit_load();
    });
    if (!g_reminderkit_handle) {
        return Nil;
    }
    return objc_getClass(name);
}

static bool rf_has_instance_method(Class cls, const char *selector_name) {
    if (!cls) {
        return false;
    }
    return class_getInstanceMethod(cls, sel_registerName(selector_name)) != NULL;
}

static bool rf_has_class_method(Class cls, const char *selector_name) {
    if (!cls) {
        return false;
    }
    return class_getClassMethod(cls, sel_registerName(selector_name)) != NULL;
}

static void rf_collect_missing(NSMutableArray<NSString *> *missing) {
    if (!g_reminderkit_handle) {
        [missing addObject:@"ReminderKit"];
        return;
    }
    Class store_class = objc_getClass("REMStore");
    Class save_class = objc_getClass("REMSaveRequest");
    Class reminder_class = objc_getClass("REMReminder");
    Class change_class = objc_getClass("REMReminderChangeItem");
    Class urgent_class = objc_getClass("REMReminderUrgentAlarmContextChangeItem");
    Class urgent_context_class = objc_getClass("REMReminderUrgentAlarmContext");
    Class object_id_class = objc_getClass("REMObjectID");
    if (!store_class) {
        [missing addObject:@"REMStore"];
    } else if (!rf_has_instance_method(store_class, "fetchReminderWithObjectID:error:")) {
        [missing addObject:@"REMStore.fetchReminderWithObjectID:error:"];
    }
    if (!save_class) {
        [missing addObject:@"REMSaveRequest"];
    } else {
        if (!rf_has_instance_method(save_class, "initWithStore:")) {
            [missing addObject:@"REMSaveRequest.initWithStore:"];
        }
        if (!rf_has_instance_method(save_class, "updateReminder:")) {
            [missing addObject:@"REMSaveRequest.updateReminder:"];
        }
        if (!rf_has_instance_method(save_class, "saveSynchronouslyWithError:")) {
            [missing addObject:@"REMSaveRequest.saveSynchronouslyWithError:"];
        }
    }
    if (!reminder_class) {
        [missing addObject:@"REMReminder"];
    } else {
        if (!rf_has_instance_method(reminder_class, "urgentAlarmContext")) {
            [missing addObject:@"REMReminder.urgentAlarmContext"];
        }
    }
    if (!urgent_context_class) {
        [missing addObject:@"REMReminderUrgentAlarmContext"];
    } else if (!rf_has_instance_method(urgent_context_class, "isUrgentStateEnabledForCurrentUser")) {
        [missing addObject:@"REMReminderUrgentAlarmContext.isUrgentStateEnabledForCurrentUser"];
    }
    if (!change_class) {
        [missing addObject:@"REMReminderChangeItem"];
    } else if (!rf_has_instance_method(change_class, "urgentAlarmContext")) {
        [missing addObject:@"REMReminderChangeItem.urgentAlarmContext"];
    }
    if (!urgent_class) {
        [missing addObject:@"REMReminderUrgentAlarmContextChangeItem"];
    } else if (!rf_has_instance_method(urgent_class, "setIsUrgentStateEnabledForCurrentUser:")) {
        [missing addObject:@"REMReminderUrgentAlarmContextChangeItem.setIsUrgentStateEnabledForCurrentUser:"];
    }
    if (!object_id_class) {
        [missing addObject:@"REMObjectID"];
    } else if (!rf_has_class_method(object_id_class, "objectIDWithURL:")) {
        [missing addObject:@"REMObjectID.objectIDWithURL:"];
    }
}

static bool rf_reminderkit_ready(void) {
    dispatch_once(&g_reminderkit_once, ^{
        rf_reminderkit_load();
    });
    if (!g_reminderkit_handle) {
        return false;
    }
    NSMutableArray<NSString *> *missing = [NSMutableArray array];
    rf_collect_missing(missing);
    return missing.count == 0;
}

rf_status rf_reminderkit_probe(char **out_missing_selectors) {
    if (!out_missing_selectors) {
        return RF_ERR_INVALID_ARGUMENT;
    }
    *out_missing_selectors = NULL;
    @autoreleasepool {
        @try {
            dispatch_once(&g_reminderkit_once, ^{
                rf_reminderkit_load();
            });
            NSMutableArray<NSString *> *missing = [NSMutableArray array];
            rf_collect_missing(missing);
            NSString *joined = [missing componentsJoinedByString:@";"];
            const char *utf8 = joined.UTF8String;
            char *copy = strdup(utf8 ? utf8 : "");
            if (!copy) {
                return RF_ERR_INTERNAL;
            }
            *out_missing_selectors = copy;
            return missing.count == 0 ? RF_OK : RF_ERR_URGENT_UNAVAILABLE;
        } @catch (NSException *exception) {
            (void)exception;
            return RF_ERR_INTERNAL;
        }
    }
}

static bool rf_valid_identifier(NSString *identifier) {
    if (identifier.length == 0) {
        return false;
    }
    return [[NSUUID alloc] initWithUUIDString:identifier] != nil;
}

static rf_status rf_fetch_reminder(NSString *identifier, id __strong *out_store, id __strong *out_reminder) {
    Class store_class = rf_class("REMStore");
    Class object_id_class = rf_class("REMObjectID");
    if (!store_class || !object_id_class) {
        return RF_ERR_URGENT_UNAVAILABLE;
    }
    NSURL *url = [NSURL URLWithString:[NSString stringWithFormat:@"x-apple-reminderkit://REMCDReminder/%@", identifier]];
    if (!url) {
        return RF_ERR_INVALID_ARGUMENT;
    }
    id object_id = [object_id_class objectIDWithURL:url];
    if (!object_id) {
        return RF_ERR_INTERNAL;
    }
    id store = [[store_class alloc] init];
    if (!store) {
        return RF_ERR_INTERNAL;
    }
    NSError *error = nil;
    id reminder = [store fetchReminderWithObjectID:object_id error:&error];
    if (!reminder) {
        return RF_ERR_NOT_FOUND;
    }
    if (out_store) {
        *out_store = store;
    }
    if (out_reminder) {
        *out_reminder = reminder;
    }
    return RF_OK;
}

rf_status rf_reminderkit_get_urgent(const char *reminder_id, bool *out_urgent) {
    if (!reminder_id || !out_urgent) {
        return RF_ERR_INVALID_ARGUMENT;
    }
    @autoreleasepool {
        @try {
            NSString *identifier = [NSString stringWithUTF8String:reminder_id];
            if (!identifier || !rf_valid_identifier(identifier)) {
                return RF_ERR_INVALID_ARGUMENT;
            }
            if (!rf_reminderkit_ready()) {
                return RF_ERR_URGENT_UNAVAILABLE;
            }
            id reminder = nil;
            rf_status status = rf_fetch_reminder(identifier, nil, &reminder);
            if (status != RF_OK) {
                return status;
            }
            if (![reminder respondsToSelector:@selector(urgentAlarmContext)]) {
                return RF_ERR_URGENT_UNAVAILABLE;
            }
            id context = [reminder urgentAlarmContext];
            if (!context || ![context respondsToSelector:@selector(isUrgentStateEnabledForCurrentUser)]) {
                return RF_ERR_URGENT_UNAVAILABLE;
            }
            *out_urgent = [context isUrgentStateEnabledForCurrentUser] ? true : false;
            return RF_OK;
        } @catch (NSException *exception) {
            (void)exception;
            return RF_ERR_INTERNAL;
        }
    }
}

rf_status rf_reminderkit_set_urgent(const char *reminder_id, bool urgent) {
    if (!reminder_id) {
        return RF_ERR_INVALID_ARGUMENT;
    }
    @autoreleasepool {
        @try {
            NSString *identifier = [NSString stringWithUTF8String:reminder_id];
            if (!identifier || !rf_valid_identifier(identifier)) {
                return RF_ERR_INVALID_ARGUMENT;
            }
            if (!rf_reminderkit_ready()) {
                return RF_ERR_URGENT_UNAVAILABLE;
            }
            id store = nil;
            id reminder = nil;
            rf_status status = rf_fetch_reminder(identifier, &store, &reminder);
            if (status != RF_OK) {
                return status;
            }
            Class save_class = rf_class("REMSaveRequest");
            if (!save_class) {
                return RF_ERR_URGENT_UNAVAILABLE;
            }
            id save = [[save_class alloc] initWithStore:store];
            if (!save) {
                return RF_ERR_INTERNAL;
            }
            id change = [save updateReminder:reminder];
            if (!change || ![change respondsToSelector:@selector(urgentAlarmContext)]) {
                return RF_ERR_URGENT_UNAVAILABLE;
            }
            id context = [change urgentAlarmContext];
            if (!context || ![context respondsToSelector:@selector(setIsUrgentStateEnabledForCurrentUser:)]) {
                return RF_ERR_URGENT_UNAVAILABLE;
            }
            [context setIsUrgentStateEnabledForCurrentUser:urgent ? YES : NO];
            NSError *error = nil;
            if (![save saveSynchronouslyWithError:&error]) {
                return RF_ERR_URGENT_UNCONFIRMED;
            }
            bool readback = false;
            rf_status read_status = rf_reminderkit_get_urgent(reminder_id, &readback);
            if (read_status != RF_OK) {
                return read_status;
            }
            if (readback != urgent) {
                return RF_ERR_URGENT_UNCONFIRMED;
            }
            return RF_OK;
        } @catch (NSException *exception) {
            (void)exception;
            return RF_ERR_INTERNAL;
        }
    }
}
