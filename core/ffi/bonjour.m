#include <arpa/inet.h>
#include <errno.h>
#include <poll.h>
#include <pthread.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include "include/reminders_ffi.h"
#include "bonjour_dns_sd.h"

static const char *const kServiceType = "_reminders-bridge._tcp";
static const int kPollIntervalMilliseconds = 100;

struct rf_bonjour_registration {
    DNSServiceRef ref;
    rf_bonjour_callback callback;
    void *context;
    pthread_t thread;
    pthread_mutex_t mutex;
    bool stop;
    bool thread_started;
};

static void rf_bonjour_dns_reply(DNSServiceRef sd_ref, DNSServiceFlags flags, DNSServiceErrorType error_code, const char *name, const char *regtype, const char *domain, void *context) {
    (void)sd_ref;
    (void)flags;
    (void)regtype;
    (void)domain;
    rf_bonjour_registration *registration = (rf_bonjour_registration *)context;
    if (!registration || !registration->callback) {
        return;
    }
    registration->callback((int32_t)error_code, name ? name : "", registration->context);
}

static bool rf_bonjour_should_stop(rf_bonjour_registration *registration) {
    pthread_mutex_lock(&registration->mutex);
    bool stop = registration->stop;
    pthread_mutex_unlock(&registration->mutex);
    return stop;
}

static void *rf_bonjour_thread(void *argument) {
    rf_bonjour_registration *registration = (rf_bonjour_registration *)argument;
    int socket_fd = DNSServiceRefSockFD(registration->ref);
    if (socket_fd < 0) {
        if (registration->callback) {
            registration->callback(-1, "", registration->context);
        }
        return NULL;
    }
    while (!rf_bonjour_should_stop(registration)) {
        struct pollfd descriptor;
        descriptor.fd = socket_fd;
        descriptor.events = POLLIN;
        descriptor.revents = 0;
        int ready = poll(&descriptor, 1, kPollIntervalMilliseconds);
        if (ready < 0) {
            if (errno == EINTR) {
                continue;
            }
            break;
        }
        if (ready == 0) {
            continue;
        }
        DNSServiceErrorType error_code = DNSServiceProcessResult(registration->ref);
        if (error_code != 0) {
            if (registration->callback) {
                registration->callback((int32_t)error_code, "", registration->context);
            }
            break;
        }
    }
    return NULL;
}

static uint16_t rf_bonjour_build_txt(const char *txt_path, const char *txt_version, uint8_t *buffer, size_t capacity, bool *ok) {
    *ok = false;
    size_t path_length = strlen(txt_path);
    size_t version_length = strlen(txt_version);
    if (path_length + 5 > 255 || version_length + 2 > 255) {
        return 0;
    }
    size_t total = 1 + 5 + path_length + 1 + 2 + version_length;
    if (total > capacity) {
        return 0;
    }
    size_t offset = 0;
    buffer[offset++] = (uint8_t)(5 + path_length);
    memcpy(buffer + offset, "path=", 5);
    offset += 5;
    memcpy(buffer + offset, txt_path, path_length);
    offset += path_length;
    buffer[offset++] = (uint8_t)(2 + version_length);
    memcpy(buffer + offset, "v=", 2);
    offset += 2;
    memcpy(buffer + offset, txt_version, version_length);
    offset += version_length;
    *ok = true;
    return (uint16_t)offset;
}

rf_status rf_bonjour_register(uint32_t interface_index, uint16_t port, const char *service_name, const char *txt_path, const char *txt_version, rf_bonjour_callback callback, void *context, rf_bonjour_registration **out_registration) {
    if (!out_registration) {
        return RF_ERR_INVALID_ARGUMENT;
    }
    *out_registration = NULL;
    if (interface_index == 0 || port == 0 || !service_name || service_name[0] == '\0' || !txt_path || txt_path[0] == '\0' || !txt_version || txt_version[0] == '\0' || !callback) {
        return RF_ERR_INVALID_ARGUMENT;
    }
    uint8_t txt_record[512];
    bool txt_ok = false;
    uint16_t txt_length = rf_bonjour_build_txt(txt_path, txt_version, txt_record, sizeof(txt_record), &txt_ok);
    if (!txt_ok) {
        return RF_ERR_INVALID_ARGUMENT;
    }
    rf_bonjour_registration *registration = calloc(1, sizeof(rf_bonjour_registration));
    if (!registration) {
        return RF_ERR_INTERNAL;
    }
    if (pthread_mutex_init(&registration->mutex, NULL) != 0) {
        free(registration);
        return RF_ERR_INTERNAL;
    }
    registration->callback = callback;
    registration->context = context;
    DNSServiceErrorType error_code = DNSServiceRegister(&registration->ref, 0, interface_index, service_name, kServiceType, NULL, NULL, htons(port), txt_length, txt_record, rf_bonjour_dns_reply, registration);
    if (error_code != 0) {
        pthread_mutex_destroy(&registration->mutex);
        free(registration);
        return RF_ERR_INTERNAL;
    }
    if (pthread_create(&registration->thread, NULL, rf_bonjour_thread, registration) != 0) {
        DNSServiceRefDeallocate(registration->ref);
        pthread_mutex_destroy(&registration->mutex);
        free(registration);
        return RF_ERR_INTERNAL;
    }
    registration->thread_started = true;
    *out_registration = registration;
    return RF_OK;
}

rf_status rf_bonjour_deregister(rf_bonjour_registration *registration) {
    if (!registration) {
        return RF_ERR_INVALID_ARGUMENT;
    }
    pthread_mutex_lock(&registration->mutex);
    registration->stop = true;
    pthread_mutex_unlock(&registration->mutex);
    if (registration->thread_started) {
        pthread_join(registration->thread, NULL);
    }
    DNSServiceRefDeallocate(registration->ref);
    pthread_mutex_destroy(&registration->mutex);
    free(registration);
    return RF_OK;
}
