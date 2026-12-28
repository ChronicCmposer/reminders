use std::ffi::{CStr, CString, c_char, c_void};
use std::ptr::null_mut;
use std::sync::{Arc, Mutex};

use libreminders::{ErrorCode, ErrorDetail};

use crate::log::LogSink;
use crate::preflight::InterfaceSelection;

pub const SERVICE_TYPE: &str = "_reminders-bridge._tcp";
pub const SERVICE_NAME: &str = "Reminders Bridge";
pub const TXT_PATH: &str = "/mcp";
pub const TXT_VERSION: &str = "1";

const RF_OK: i32 = 0;

#[repr(C)]
struct RfBonjourRegistration {
    _private: [u8; 0],
}

unsafe extern "C" {
    fn rf_bonjour_register(
        interface_index: u32,
        port: u16,
        service_name: *const c_char,
        txt_path: *const c_char,
        txt_version: *const c_char,
        callback: Option<unsafe extern "C" fn(i32, *const c_char, *mut c_void)>,
        context: *mut c_void,
        out_registration: *mut *mut RfBonjourRegistration,
    ) -> i32;
    fn rf_bonjour_deregister(registration: *mut RfBonjourRegistration) -> i32;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BonjourEvent {
    pub status: i32,
    pub name: String,
}

struct CallbackState {
    latest: Mutex<Option<BonjourEvent>>,
    log: Option<Arc<dyn LogSink>>,
}

unsafe extern "C" fn on_bonjour_event(status: i32, name: *const c_char, context: *mut c_void) {
    if context.is_null() {
        return;
    }
    let state = unsafe { &*(context as *const CallbackState) };
    let name_text = if name.is_null() {
        String::new()
    } else {
        unsafe { CStr::from_ptr(name) }
            .to_string_lossy()
            .into_owned()
    };
    if let Some(log) = &state.log {
        if status == 0 {
            log.info(&format!("bonjour registered name={name_text:?} status={status}"));
        } else {
            log.error(&format!(
                "bonjour registration failed name={name_text:?} status={status}"
            ));
        }
    }
    if let Ok(mut slot) = state.latest.lock() {
        *slot = Some(BonjourEvent {
            status,
            name: name_text,
        });
    }
}

pub struct BonjourRegistration {
    handle: *mut RfBonjourRegistration,
    state: Box<CallbackState>,
}

impl BonjourRegistration {
    pub fn register(
        selection: &InterfaceSelection,
        port: u16,
        log: Option<Arc<dyn LogSink>>,
    ) -> Result<Self, ErrorDetail> {
        if selection.index == 0 {
            return Err(ErrorDetail::new(
                ErrorCode::InvalidArgument,
                "bonjour registration requires a non-zero interface index",
            ));
        }
        if port == 0 {
            return Err(ErrorDetail::new(
                ErrorCode::InvalidArgument,
                "bonjour registration requires a bound port",
            ));
        }
        let service_name = constant_c_string(SERVICE_NAME, "service name")?;
        let txt_path = constant_c_string(TXT_PATH, "txt path")?;
        let txt_version = constant_c_string(TXT_VERSION, "txt version")?;
        let state = Box::new(CallbackState {
            latest: Mutex::new(None),
            log,
        });
        let context = (&*state as *const CallbackState as *mut CallbackState).cast::<c_void>();
        let mut handle: *mut RfBonjourRegistration = null_mut();
        let status = unsafe {
            rf_bonjour_register(
                selection.index,
                port,
                service_name.as_ptr(),
                txt_path.as_ptr(),
                txt_version.as_ptr(),
                Some(on_bonjour_event),
                context,
                &mut handle,
            )
        };
        if status != RF_OK {
            return Err(ErrorDetail::new(
                ErrorCode::InternalError,
                format!("bonjour register failed with status {status}"),
            ));
        }
        if handle.is_null() {
            return Err(ErrorDetail::new(
                ErrorCode::InternalError,
                "bonjour register returned a null handle",
            ));
        }
        Ok(Self { handle, state })
    }

    pub fn latest(&self) -> Option<BonjourEvent> {
        self.state
            .latest
            .lock()
            .ok()
            .and_then(|slot| slot.clone())
    }
}

impl Drop for BonjourRegistration {
    fn drop(&mut self) {
        if self.handle.is_null() {
            return;
        }
        let status = unsafe { rf_bonjour_deregister(self.handle) };
        self.handle = null_mut();
        if status != RF_OK {
            if let Some(log) = &self.state.log {
                log.error(&format!("bonjour deregister failed with status {status}"));
            }
        }
    }
}

fn constant_c_string(value: &str, field: &str) -> Result<CString, ErrorDetail> {
    CString::new(value).map_err(|_| {
        ErrorDetail::new(
            ErrorCode::InternalError,
            format!("bonjour {field} must not contain a NUL byte"),
        )
    })
}
