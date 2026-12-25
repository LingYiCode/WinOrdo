//! A fixed HTTPS HEAD request. No response body, cookies, credentials or redirects.
use crate::updates::{Check, Failure, parse_latest};
use std::{ffi::c_void, ptr};
use windows::{
    Win32::{
        Foundation::{CloseHandle, HANDLE},
        Networking::WinHttp::*,
        Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation},
        System::Threading::{GetCurrentProcess, OpenProcessToken},
    },
    core::{Error, PCWSTR, w},
};

struct HttpHandle(*mut c_void);

impl HttpHandle {
    fn new(raw: *mut c_void) -> Result<Self, Failure> {
        if raw.is_null() {
            return Err(network_error(Error::from_thread()));
        }
        Ok(Self(raw))
    }
}

impl Drop for HttpHandle {
    fn drop(&mut self) {
        unsafe {
            let _ = WinHttpCloseHandle(self.0);
        }
    }
}

fn network_error(error: Error) -> Failure {
    match error.code().0 as u32 & 0xffff {
        ERROR_WINHTTP_TIMEOUT => Failure::Timeout,
        ERROR_WINHTTP_SECURE_FAILURE | ERROR_WINHTTP_SECURE_FAILURE_PROXY => {
            Failure::SecureConnection
        }
        _ => Failure::Network,
    }
}

/// Call only on a worker. All WinHTTP handles stay on that thread and close
/// in reverse order. Windows validates the HTTPS certificate.
pub fn latest() -> Check {
    with_connection_retry(request)
}

fn with_connection_retry(mut attempt: impl FnMut() -> Check) -> Check {
    match attempt() {
        Err(Failure::Network) => attempt(),
        result => result,
    }
}

fn request() -> Check {
    unsafe {
        let session = HttpHandle::new(WinHttpOpen(
            w!("WinOrdo"),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        ))?;
        WinHttpSetTimeouts(session.0, 3000, 4000, 4000, 6000).map_err(network_error)?;
        let connection = HttpHandle::new(WinHttpConnect(session.0, w!("github.com"), 443, 0))?;
        let request = HttpHandle::new(WinHttpOpenRequest(
            connection.0,
            w!("HEAD"),
            w!("/LingYiCode/WinOrdo/releases/latest"),
            PCWSTR::null(),
            PCWSTR::null(),
            ptr::null(),
            WINHTTP_FLAG_SECURE | WINHTTP_FLAG_REFRESH,
        ))?;
        let disabled =
            WINHTTP_DISABLE_REDIRECTS | WINHTTP_DISABLE_AUTHENTICATION | WINHTTP_DISABLE_COOKIES;
        WinHttpSetOption(
            Some(request.0),
            WINHTTP_OPTION_DISABLE_FEATURE,
            Some(&disabled.to_ne_bytes()),
        )
        .map_err(network_error)?;
        WinHttpSendRequest(request.0, None, None, 0, 0, 0).map_err(network_error)?;
        WinHttpReceiveResponse(request.0, ptr::null_mut()).map_err(network_error)?;

        let mut status = 0_u32;
        let mut bytes = size_of_val(&status) as u32;
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some(ptr::from_mut(&mut status).cast()),
            &mut bytes,
            ptr::null_mut(),
        )
        .map_err(|_| Failure::InvalidResponse)?;
        if !(300..400).contains(&status) {
            return parse_latest(status, "");
        }
        let mut buffer = [0u16; 512];
        let mut bytes = size_of_val(&buffer) as u32;
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_LOCATION,
            PCWSTR::null(),
            Some(buffer.as_mut_ptr().cast()),
            &mut bytes,
            ptr::null_mut(),
        )
        .map_err(|_| Failure::InvalidResponse)?;
        let location = String::from_utf16(&buffer[..bytes as usize / 2])
            .map_err(|_| Failure::InvalidResponse)?;
        parse_latest(status, &location)
    }
}

/// Reports the current process token without requesting elevation.
pub fn elevated() -> Option<bool> {
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).ok()?;
        let mut info = TOKEN_ELEVATION::default();
        let mut len = 0;
        let read = GetTokenInformation(
            token,
            TokenElevation,
            Some(ptr::from_mut(&mut info).cast()),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut len,
        );
        let _ = CloseHandle(token);
        read.ok().map(|()| info.TokenIsElevated != 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retries_a_connection_failure_only_once() {
        let mut calls = 0;
        let result = with_connection_retry(|| {
            calls += 1;
            Err(Failure::Network)
        });
        assert_eq!(calls, 2);
        assert_eq!(result, Err(Failure::Network));

        let version = crate::updates::CURRENT.clone();
        let mut replies = [Err(Failure::Network), Ok(version.clone())].into_iter();
        assert_eq!(
            with_connection_retry(|| replies.next().unwrap()),
            Ok(version)
        );
    }

    #[test]
    fn accepts_the_first_result_for_success_and_other_failures() {
        for response in [
            Ok(crate::updates::CURRENT.clone()),
            Err(Failure::Timeout),
            Err(Failure::Limited),
            Err(Failure::SecureConnection),
            Err(Failure::InvalidResponse),
            Err(Failure::Unavailable),
        ] {
            let mut calls = 0;
            let result = with_connection_retry(|| {
                calls += 1;
                response.clone()
            });
            assert_eq!(calls, 1);
            assert_eq!(result, response);
        }
    }
}
