//! Кладёт WinDivert рядом с исполняемым файлом.
//!
//! Встроенный обход DPI линкуется с WinDivert.dll динамически, а драйвер
//! `WinDivert64.sys` загружается из каталога exe при первом обращении.
//! Копируем оба файла из `vendor/windivert/x64` в `target/<profile>/`,
//! чтобы `cargo run` и release-сборка работали без ручных шагов.

use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=vendor/windivert/x64/WinDivert.dll");
    println!("cargo:rerun-if-changed=vendor/windivert/x64/WinDivert64.sys");

    // OUT_DIR = target/<profile>/build/<pkg>-<hash>/out → три уровня вверх.
    let Some(out_dir) = std::env::var_os("OUT_DIR").map(PathBuf::from) else {
        return;
    };
    let Some(target_dir) = out_dir.ancestors().nth(3) else {
        return;
    };
    for name in ["WinDivert.dll", "WinDivert64.sys"] {
        let src = PathBuf::from("vendor/windivert/x64").join(name);
        if !src.exists() {
            println!("cargo:warning=нет {} — встроенный Zapret не запустится", src.display());
            continue;
        }
        let dst = target_dir.join(name);
        // Ошибку копирования не превращаем в ошибку сборки: dll может быть
        // занят запущенным экземпляром, тогда просто предупреждаем.
        if let Err(err) = std::fs::copy(&src, &dst) {
            println!(
                "cargo:warning=не удалось скопировать {} в {}: {err}",
                src.display(),
                dst.display()
            );
        }
    }
}
