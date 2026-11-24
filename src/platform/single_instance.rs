//! Один экземпляр приложения: именованный мьютекс.
//! Второй запуск просто показывает окно первого и завершается.

use windows_sys::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
use windows_sys::Win32::System::Threading::CreateMutexW;

pub struct SingleInstance {
    handle: *mut std::ffi::c_void,
}

unsafe impl Send for SingleInstance {}

impl SingleInstance {
    /// Возвращает `None`, если приложение уже запущено.
    pub fn acquire(name: &str) -> Option<Self> {
        let wide = crate::platform::winapi::wide(name);
        unsafe {
            let handle = CreateMutexW(std::ptr::null(), 0, wide.as_ptr());
            if handle.is_null() {
                // Не смогли создать мьютекс — не блокируем запуск.
                return Some(Self {
                    handle: std::ptr::null_mut(),
                });
            }
            if GetLastError() == ERROR_ALREADY_EXISTS {
                windows_sys::Win32::Foundation::CloseHandle(handle);
                return None;
            }
            Some(Self { handle })
        }
    }

    /// Ждёт освобождения мьютекса: повышенный экземпляр может стартовать
    /// раньше, чем завершится процесс, который его запустил.
    pub fn acquire_wait(name: &str, timeout: std::time::Duration) -> Option<Self> {
        let started = std::time::Instant::now();
        loop {
            if let Some(instance) = Self::acquire(name) {
                return Some(instance);
            }
            if started.elapsed() >= timeout {
                return None;
            }
            std::thread::sleep(std::time::Duration::from_millis(120));
        }
    }
}

impl Drop for SingleInstance {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            unsafe {
                windows_sys::Win32::Foundation::CloseHandle(self.handle);
            }
        }
    }
}

