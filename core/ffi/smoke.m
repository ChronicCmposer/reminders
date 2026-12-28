#import <EventKit/EventKit.h>
#include "smoke.h"

bool reminders_ffi_smoke_authorized(void) {
    EKAuthorizationStatus status = [EKEventStore authorizationStatusForEntityType:EKEntityTypeReminder];
    return status == EKAuthorizationStatusFullAccess;
}
