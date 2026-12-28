#ifndef REMINDERS_BONJOUR_DNS_SD_H
#define REMINDERS_BONJOUR_DNS_SD_H

#include <stdint.h>

typedef struct _DNSServiceRef_t *DNSServiceRef;
typedef uint32_t DNSServiceFlags;
typedef int32_t DNSServiceErrorType;

typedef void (*DNSServiceRegisterReply)(DNSServiceRef sdRef, DNSServiceFlags flags, DNSServiceErrorType errorCode, const char *name, const char *regtype, const char *domain, void *context);

DNSServiceErrorType DNSServiceRegister(DNSServiceRef *sdRef, DNSServiceFlags flags, uint32_t interfaceIndex, const char *name, const char *regtype, const char *domain, const char *host, uint16_t port, uint16_t txtLen, const void *txtRecord, DNSServiceRegisterReply callBack, void *context);
DNSServiceErrorType DNSServiceProcessResult(DNSServiceRef sdRef);
int DNSServiceRefSockFD(DNSServiceRef sdRef);
void DNSServiceRefDeallocate(DNSServiceRef sdRef);

#endif
