# AGENTS.md

Правила для ИИ-агентов, работающих в этом репозитории.

## Что это

`BLOKIROVKA` — нативное Windows-приложение (Rust + egui) в трее, которое заменяет связку
VPN + Zapret + TgWsProxy. Внешним бинарником остаётся только `sing-box` (VPN); обход DPI
(sonicdpi + WinDivert) и Telegram-прокси встроены в процесс.

## Обязательно перед изменениями

1. Прочитать `docs/ARCHITECTURE.md` (модули и потоки) и `docs/DECISIONS.md` (почему так).
2. Прочитать `docs/HANDOFF.md` — там среда, грабли и что ещё не проверено.
3. Для любых изменений UI — прочитать `docs/DESIGN.md` и собирать экран только из
   примитивов `src/ui/widgets.rs`. Цвета и отступы не задавать вручную в экранах.
4. Сборка только GNU-тулчейном: `rust-toolchain.toml` и `.cargo/config.toml` менять нельзя
   (MSVC-линкера на машине нет).

## Команды

```powershell
cargo check
cargo test          # ожидается 30+ зелёных
cargo build --release
.\target\debug\blokirovka.exe --check
```

## Правила кода

- Комментарии, логи и UI-тексты — **по-русски**; идентификаторы — по-английски.
- Движок (`src/core/runtime.rs`) — единственный владелец состояния: `servers`, `subscriptions`,
  `vpn.split_domains`, `vpn.selected_server`, `dpi.best_by_network`, `auto.last_network`.
  UI присылает `Command` и **не должен** затирать эти поля при `SaveConfig`.
- UI не блокируется: пробы и сеть — только в tokio-потоке, результат через `Snapshot`.
- Любой новый дочерний процесс — через `components::process::spawn` (Job Object обязателен).
- Новые внешние загрузки — через `components::download` (HTTPS, SHA-256, безопасный zip).
- Не добавлять зависимости без нужды: цель — минимальный размер и потребление памяти.
- Не логировать секреты (UUID, пароли, secret TgWsProxy) — только `util::mask_secret`.

## Грабли (сокращённо)

- egui 0.32: `CornerRadius::same(u8)`, `Stroke::new(1.0_f32, …)`, `weak_text_color: Option<_>`.
- egui 0.32: `ui.button`/`add_sized` не тянет кнопку на всю ширину — используйте
  `Button::min_size`; `Frame::show` не растягивает карточку — используйте `widgets::card`.
- UI: не использовать глифы `✕` и эмодзи-флаги — в Segoe UI Variable их нет, рисуется
  квадрат. Для закрытия/удаления — `×` или рисуемая линиями иконка.
- eframe 0.32: окно показывается после первого кадра даже при `with_visible(false)` —
  используется `hide_frames` в `App::update`.
- tray-icon 0.26: иконка живёт в своём потоке с `pump_messages`, не в `App`.
- `sing-box` 1.14: никаких `set_system_proxy`, `dns` outbound, `independent_cache`, TUN `sniff`.
  После правок конфига запускать `--check` (он делает `sing-box check`).
- Zapret: `.bat` не запускать, только парсить argv и подставлять hostlist.
- PowerShell показывает кириллицу из логов как `?` — файлы в UTF-8, это не баг.

## Перед завершением задачи

- [ ] `cargo check` и `cargo test` зелёные
- [ ] `--check` проходит, `check-report.txt` без ошибок
- [ ] Обновлены `docs/ROADMAP.md` / `docs/HANDOFF.md`, если изменился объём работ или грабли
- [ ] В ответе: что сделано, что проверено вживую, что осталось проверить человеку
