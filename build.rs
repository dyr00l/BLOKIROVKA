//! Кладёт WinDivert рядом с исполняемым файлом.
//!
//! Встроенный обход DPI линкуется с WinDivert.dll динамически, а драйвер
//! `WinDivert64.sys` загружается из каталога exe при первом обращении.
//! Копируем оба файла из `vendor/windivert/x64` в `target/<profile>/`,
//! чтобы `cargo run` и release-сборка работали без ручных шагов.

use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=vendor/windivert/x64/WinDivert.dll");
    println!("cargo:rerun-if-changed=vendor/windivert/x64/WinDivert64.sys");

    // Иконка exe: без ресурса Windows показывает в Проводнике, поиске и на
    // панели задач стандартную заглушку, даже если окно рисует свою иконку.
    embed_icon();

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

/// Встраивает `assets/blokirovka.ico` в exe через windres (GNU-тулчейн).
fn embed_icon() {
    let icon = PathBuf::from("assets/blokirovka.ico");
    if !icon.exists() {
        println!("cargo:warning=assets/blokirovka.ico не найден — exe без иконки");
        return;
    }
    println!("cargo:rerun-if-changed=assets/blokirovka.ico");
    let Some(out_dir) = std::env::var_os("OUT_DIR").map(PathBuf::from) else {
        return;
    };
    let icon_path = icon
        .canonicalize()
        .unwrap_or(icon)
        .display()
        .to_string()
        .replace('\\', "/");
    let rc = out_dir.join("blokirovka.rc");
    if std::fs::write(&rc, format!("IDI_ICON1 ICON \"{icon_path}\"\n")).is_err() {
        return;
    }
    let res = out_dir.join("blokirovka.res");
    let windres = ["windres", "x86_64-w64-mingw32-windres"]
        .into_iter()
        .find(|name| Command::new(name).arg("--version").output().is_ok());
    let Some(windres) = windres else {
        println!("cargo:warning=windres не найден — exe без иконки");
        return;
    };
    match Command::new(windres)
        .arg("-O")
        .arg("coff")
        .arg("-i")
        .arg(&rc)
        .arg("-o")
        .arg(&res)
        .output()
    {
        Ok(output) if output.status.success() => {
            println!("cargo:rustc-link-arg={}", res.display());
        }
        Ok(output) => println!(
            "cargo:warning=windres: {}",
            String::from_utf8_lossy(&output.stderr)
        ),
        Err(err) => println!("cargo:warning=windres не запустился: {err}"),
    }
}
