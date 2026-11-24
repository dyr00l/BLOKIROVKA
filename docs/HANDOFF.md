# HANDOFF — как продолжить работу

Документ для следующей модели/разработчика. Здесь только то, что нельзя быстро понять из кода.

## Среда этой машины

- Windows 10/11 x64, DPI 96, экран 1920×1080.
- **Только GNU-тулчейн**: MSVC `link.exe` отсутствует. `rust-toolchain.toml` пинит
  `stable-x86_64-pc-windows-gnu` — не удалять и не переключать на MSVC.
- Сессия разработки запускалась **без прав администратора** → TUN и Zapret на ней не стартуют.
  Это не баг.
- Текущая сеть: `192.168.0.0/24`. YouTube и Telegram в ней **реально заблокированы** —
  удобно для проверки Auto (он должен эскалировать на Zapret, а без прав — просить VPN).
- `cargo build` ≈ 8 с инкрементально, `cargo test` — 30 тестов, проходят.

## Быстрые команды

```powershell
cd D:\BLOKIROVKA
cargo check                     # быстрая проверка типов
cargo test                      # 30 тестов
cargo build                     # debug, с консолью (удобно видеть логи)
cargo build --release           # целевой бинарник: target\release\blokirovka.exe
.\target\debug\blokirovka.exe --check    # самодиагностика, пишет check-report.txt
.\target\debug\blokirovka.exe --silent   # старт скрыто, как при автозапуске
```

Логи: `%LOCALAPPDATA%\Blokirovka\logs\blokirovka.log.YYYY-MM-DD` (UTF-8).
PowerShell в консоли показывает кириллицу как `?` — читать файл через `Get-Content -Encoding UTF8`
или `[IO.File]::ReadAllText`, это не проблема приложения.

## Данные на этой машине

```
%LOCALAPPDATA%\Blokirovka\
  config.toml
  state.json
  check-report.txt
  logs\
  components\singbox\   sing-box 1.14.4 + wintun.dll
  components\zapret\    Flowseal 1.10.4, 22 стратегии
  components\tgws\
  runtime\singbox\config.json
```

## Как проверять UI без рук (PowerShell + user32)

Окно называется `BLOKIROVKA`. Полезные приёмы, уже проверенные:

```powershell
# rect окна
Add-Type @"
using System;using System.Runtime.InteropServices;
public class W { [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out R r);
 public struct R { public int L,T,Rt,B; } }
"@
$p = Get-Process blokirovka; $r = New-Object W+R
[void][W]::GetWindowRect($p.MainWindowHandle, [ref]$r); "$($r.L),$($r.T),$($r.Rt),$($r.B)"
```

- Скриншот области: `Graphics.CopyFromScreen` в `Bitmap` и `Save(..., Png)`.
- Клик: `SetCursorPos` + `mouse_event(0x0002/0x0004)`.
- **Перед кликом** вызвать `SetForegroundWindow`, иначе клик уйдёт другому окну.
- Скрытие/показ окна видно через `IsWindowVisible` (перечислять окна процесса через
  `EnumWindows`, `GetWindowThreadProcessId`, `GetWindowTextW`; `MainWindowHandle` иногда 0).
- Второй экземпляр проверять так: запустить `--silent`, затем обычный запуск → окно должно
  стать видимым, а процессов остаться один.

## Что уже проверено вживую

- Окно рисуется 1100×780, заголовок `BLOKIROVKA`, иконка трея создаётся.
- Закрытие по «×» прячет окно в трей (`close_to_tray = true`), процесс живёт.
- `--silent` стартует скрыто; повторный запуск показывает окно, экземпляр один.
- `--check` → «итог: всё готово», «проверка схемы: ок» на sing-box 1.14.4.
- Auto без прав: пишет «нет прав администратора для Zapret», не зацикливается.
- Пробы не блокируют UI: снапшот публикуется сразу, затем `probing = true` → результаты.
- Fluent-интерфейс снят скриншотами при 1100×780 на всех экранах (главная, VPN, подписки,
  сервисы, настройки, журнал): карточки одной ширины, настройки прокручиваются,
  VPN-список не обрезает «Добавить сервер» и split-домены.
- Журнал после `strip_ansi` показывает чистый текст без `[31mERROR[0m`.
- `display_name` убирает эмодзи-флаги, которые Segoe UI Variable рисует как рамки.

## Что НЕ проверено (нужен человек)

1. **Меню трея**: ЛКМ открывает окно, ПКМ показывает Auto/VPN/Zapret/TgWsProxy/Диагностика/Выход,
   пункты реально переключают состояние. Трей теперь живёт в отдельном потоке
   (`platform::tray::spawn` + `winapi::pump_messages`), но живой клик по иконке не выполнялся.
2. **Запуск от администратора**: TUN, winws, задача Планировщика с `/RL HIGHEST`.
3. **Реальный VPN**: нужна подписка или `vless://`-ссылка. Проверить TUN-split, полный туннель,
   локальный прокси, переключение серверов, пинг.
4. **Автоподбор Zapret** на сети, где YouTube заблокирован, но не полностью.

## Грабли

- **Запущенный экземпляр блокирует `target\debug\blokirovka.exe`.** Если приложение было
  запущено от администратора, обычная консоль не сможет его ни остановить, ни перезаписать:
  сначала «Выход» в трее, потом сборка. Для проверки кода без остановки используйте
  `cargo build --target-dir target-check`.
- egui 0.32: `CornerRadius::same(u8)`, `Stroke::new(1.0_f32, …)`,
  `Visuals.weak_text_color: Option<Color32>`; `ScrollStyle::foreground_color` включает цвет
  скроллбара из `widgets` (иначе он берёт цвет текста и выглядит ярко).
- UI: `Frame::show` не растягивает карточку — только `widgets::card`; `Button` не тянется
  на всю ширину через `add_sized`, нужен `min_size`. Стиль — `docs/DESIGN.md`.
- Segoe UI Variable не содержит `✕` (U+2715) и эмодзи-флагов: получаются квадраты.
  Для закрытия — `×`, флаги вырезаются `util::display_name`.
- eframe 0.32 показывает окно после первого кадра даже при `with_visible(false)` — поэтому в
  `App::update` есть счётчик `hide_frames`, который прячет окно ещё раз.
- tray-icon 0.26: иконка должна жить в потоке с циклом сообщений Windows. В `App` её держать
  нельзя — окно может быть скрыто, и сообщения не прокачиваются.
- Не запускать `.bat`-стратегии Zapret напрямую: только парсить argv (`components::zapret`).
- `sing-box` 1.14: убраны `set_system_proxy`, `dns` outbound, `independent_cache`, TUN `sniff`;
  DNS перехватывается правилом `hijack-dns`. При правках конфига — сразу `--check`.
- Debug-сборка имеет консольное окно; release — `windows_subsystem = "windows"`.
- Job Object обязателен: без него после падения приложения остаются `sing-box`/`winws`.

## Следующие шаги (по приоритету)

1. Ручной чек-лист выше: трей → админ → VPN → Zapret.
2. Косметика главного экрана: убрать обрезку карточек при 1100×780 (или уменьшить отступы).
3. Маршрутизация по приложениям (`process_name`) в `singbox::build_config`.
4. Подпись/установщик, затем автообновление.
5. Держать `docs/ROADMAP.md` в актуальном состоянии при каждом изменении объёма работ.

## Стиль работы

- Комментарии и пользовательские строки — по-русски, код и имена — по-английски.
- Перед коммитом: `cargo check`, `cargo test`, `--check`.
- Не добавлять тяжёлые зависимости: цель — минимальное потребление памяти и быстрый старт.
