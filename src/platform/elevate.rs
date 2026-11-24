//! Перезапуск приложения с правами администратора через UAC.
//!
//! Сам процесс не может повысить свои права, поэтому запускаем копию через
//! PowerShell `Start-Process -Verb RunAs` и выходим. Задержка нужна, чтобы
//! освободился мьютекс единственного экземпляра.

use std::os::windows::process::CommandExt;
use std::process::Command;

use base64::Engine;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub fn restart() -> anyhow::Result<()> {
    let exe = std::env::current_exe()?;
    let path = exe.display().to_string().replace('\'', "''");
    let script = format!(
        "Start-Sleep -Milliseconds 1400; Start-Process -FilePath '{path}' -Verb RunAs"
    );
    let utf16: Vec<u8> = script
        .encode_utf16()
        .flat_map(|unit| unit.to_le_bytes())
        .collect();
    let encoded = base64::engine::general_purpose::STANDARD.encode(utf16);
    Command::new("powershell")
        .args([
            "-NoProfile",
            "-WindowStyle",
            "Hidden",
            "-EncodedCommand",
            &encoded,
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()?;
    Ok(())
}
