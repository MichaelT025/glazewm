use std::sync::OnceLock;

use windows::Win32::{
  Foundation::{CloseHandle, HANDLE},
  Security::{
    GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation,
    TokenIntegrityLevel, TokenUIAccess, TOKEN_INFORMATION_CLASS,
    TOKEN_MANDATORY_LABEL, TOKEN_QUERY,
  },
  System::Threading::{
    GetCurrentProcessId, OpenProcess, OpenProcessToken,
    PROCESS_QUERY_LIMITED_INFORMATION,
  },
};

/// Access of the current process. Can't change while it's running.
static CURRENT_ACCESS: OnceLock<ProcessAccess> = OnceLock::new();

/// Properties of a process that determine which windows it can control.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ProcessAccess {
  /// Integrity level (e.g. `0x2000` for regular apps and `0x3000` for
  /// apps that are running as admin).
  integrity_level: u32,

  /// Whether the process can control windows with any integrity level.
  has_ui_access: bool,
}

impl ProcessAccess {
  /// Gets whether the current process can control the windows of the given
  /// process.
  pub(crate) fn can_control(process_id: u32) -> crate::Result<bool> {
    let current = if let Some(current) = CURRENT_ACCESS.get() {
      *current
    } else {
      // SAFETY: Has no preconditions.
      let current = Self::of_process(unsafe { GetCurrentProcessId() })?;
      *CURRENT_ACCESS.get_or_init(|| current)
    };

    Ok(
      current.has_ui_access
        || Self::of_process(process_id).is_ok_and(|target| {
          target.integrity_level <= current.integrity_level
        }),
    )
  }

  fn of_process(process_id: u32) -> crate::Result<Self> {
    // SAFETY: The handle is closed below.
    let process = unsafe {
      OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process_id)
    }?;

    let mut token = HANDLE::default();

    // SAFETY: `process` is a valid handle and `token` is valid for writes.
    let result =
      unsafe { OpenProcessToken(process, TOKEN_QUERY, &raw mut token) };

    // SAFETY: `process` is a valid handle that's not used afterwards.
    let _ = unsafe { CloseHandle(process) };
    result?;

    let access = Self::of_token(token);

    // SAFETY: `token` is a valid handle that's not used afterwards.
    let _ = unsafe { CloseHandle(token) };

    access
  }

  fn of_token(token: HANDLE) -> crate::Result<Self> {
    // The label is followed by the SID that it points to. `u64` ensures
    // that the buffer is sufficiently aligned.
    let mut label_buffer = [0u64; 16];
    Self::token_information(
      token,
      TokenIntegrityLevel,
      &mut label_buffer,
    )?;

    // SAFETY: The buffer was filled with a `TOKEN_MANDATORY_LABEL`, whose
    // SID points to within the same buffer. The last sub authority of the
    // SID is the integrity level, and there's always at least one.
    let integrity_level = unsafe {
      let label = &*label_buffer.as_ptr().cast::<TOKEN_MANDATORY_LABEL>();
      let count = *GetSidSubAuthorityCount(label.Label.Sid);
      *GetSidSubAuthority(
        label.Label.Sid,
        u32::from(count.saturating_sub(1)),
      )
    };

    let mut ui_access = [0u32; 1];
    Self::token_information(token, TokenUIAccess, &mut ui_access)?;

    Ok(Self {
      integrity_level,
      has_ui_access: ui_access[0] != 0,
    })
  }

  /// Reads information of a token into the given buffer.
  fn token_information<T>(
    token: HANDLE,
    class: TOKEN_INFORMATION_CLASS,
    buffer: &mut [T],
  ) -> crate::Result<()> {
    let buffer_size = u32::try_from(std::mem::size_of_val(buffer))?;
    let mut returned_size = 0;

    // SAFETY: `buffer` is valid for writes of `buffer_size` bytes.
    unsafe {
      GetTokenInformation(
        token,
        class,
        Some(buffer.as_mut_ptr().cast()),
        buffer_size,
        &raw mut returned_size,
      )
    }?;

    Ok(())
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn can_control_own_process() {
    let process_id = unsafe { GetCurrentProcessId() };
    assert!(ProcessAccess::can_control(process_id).unwrap());

    let access = ProcessAccess::of_process(process_id).unwrap();
    assert!(access.integrity_level >= 0x1000);
    assert!(access.integrity_level <= 0x4000);
  }

  #[test]
  fn cannot_control_process_without_access() {
    // PID of the "System" process.
    assert!(!ProcessAccess::can_control(4).unwrap());
  }
}
