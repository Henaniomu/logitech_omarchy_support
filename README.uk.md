# hw_customize

[English](README.md) | **Українська**

Невеликий застосунок на Rust замість [Solaar](https://github.com/pwr-Solaar/Solaar) для двох пристроїв Logitech:
клавіатури **G515 LS TKL** (ресивер Lightspeed) і миші **MX Master 4** (ресивер Bolt).
Написаний для [Omarchy](https://omarchy.org/) (Arch Linux + Hyprland), де додатково дає кругові меню.

- **Підсвітка клавіатури:** статичний колір, колір окремих клавіш, яскравість, вимкнення при простої та анімовані ефекти
  (дихання, веселка, хвиля, брижі), які малює сам демон.
- **Заряд на клавішах:** заряд клавіатури на цифровому ряду, заряд миші на `F1`-`F4`.
- **Кнопки миші:** виконати команду, завібрувати або відкрити кругове меню з кнопок Gesture та Haptic-панелі.
- **Кругові меню:** затисніть кнопку, посуньте мишу до сектора, відпустіть для вибору; небезпечні дії питають підтвердження.
- **Вібровідгук:** вібрація на події (`hwd event warning`) і в круговому меню.
- **Веб-інтерфейс** (`hw_customize`): окремий процес, що запускається за потреби й редагує конфіг.
- **Легкий:** демон працює в одному потоці, займає близько 3 МБ пам'яті й простоює між подіями. Запускається як user-сервіс systemd.

Перевірено саме на цих двох пристроях. Інші пристрої Logitech з HID++ 2.0 можуть бути виявлені, але не підтримуються.
Веб-інтерфейс наразі лише українською.

## Вимоги

- Linux з `hidraw` і systemd (user-сервіси); для збірки потрібен Rust (`cargo`).
- Кругові меню потребують оболонки Omarchy (Quickshell) і Hyprland. Без них решта працює.
- Меню викликають `hyprctl` (Hyprland з Lua-конфігурацією, 0.57+, диспетчери `hl.dsp.*`), `jq` та `omarchy-shell`.

## Встановлення

```bash
# 1. Один раз: права на /dev/hidraw* для вашого користувача (потрібен sudo)
sudo install -m644 packaging/71-logitech.rules /etc/udev/rules.d/
sudo udevadm control --reload && sudo udevadm trigger --subsystem-match=hidraw
# 2. Збірка, установка й запуск (без sudo)
scripts/install.sh
```

Скрипт ставить `~/.local/bin/{hwd,hw_customize,hw-keys}`, user-юніт `hwd.service`, хуки Omarchy (`battery-low`, `post-update`),
плагін кругових меню для оболонки (`~/.config/omarchy/plugins/henaniomu.radial`, вмикається автоматично) і ярлик у лаунчері.
Повторний запуск оновлює до нової збірки. Якщо файли плагіна змінилися, оболонка Omarchy один раз перезапускається.

## Веб-інтерфейс

```bash
hw_customize                      # http://127.0.0.1:7878, відкриває браузер; Ctrl-C зупиняє
hw_customize --port 7900 --no-open
```

Це звичайний процес на передньому плані: після закриття нічого не лишається у фоні.
Адреса містить одноразовий токен (без нього сервер відповідає 401); сервер слухає лише loopback і перевіряє `Host` та `Origin`.
Вкладки: клавіатура (ефект, кольори, яскравість, простій, колір окремих клавіш, заряд), миша (дія кожної кнопки, кругове меню та його вібрації),
відгук (рівень вібрації, галерея хвиль, події).
«Зберегти й застосувати» записує конфіг (з копією `config.toml.bak`) і просить демон перечитати його; помилка валідації показується,
а попередня конфігурація лишається чинною. Збереження з інтерфейсу переписує файл заново, тож власні коментарі губляться (вони лишаються в `config.toml.bak`).

## Кругові меню

Прив'яжіть кнопку до меню (інтерфейс: Миша, тип «Меню») або в конфігу:

```toml
[mouse.buttons.haptic]    # панель під великим пальцем
on_press = { type = "radial", menu = "actions", tick = "sharp_state_change", choose = "completed" }
[mouse.buttons.gesture]   # малі кнопки над великим пальцем
on_press = { type = "radial", menu = "switcher" }
```

Затисніть кнопку, посуньте мишу до сектора, відпустіть, щоб вибрати; відпускання в центрі скасовує.
`tick` / `choose` — хвилі вібрації при зміні підсвіченого сектора / при виборі; порожній рядок вимикає цю вібрацію.
Курсор повертається туди, де був.

- **`actions`:** Copy, Paste, Cut, Select all, Clipboard history, Screenshot, Emoji, Close window.
  Копіювання й вставка в терміналах йдуть як `Ctrl+Shift+C/V`, тож `Ctrl+C` ніколи не вб'є процес. Close window просить підтвердження
  (клік підтверджує; без відповіді 5 с або `Esc` скасовує).
- **`switcher`:** внутрішнє кільце — робочі столи 1-5 блоку активного монітора з кількістю вікон,
  зовнішнє — останні вікна з іконками застосунків.

Вміст меню лежить у `~/.config/omarchy/plugins/henaniomu.radial/menus.json` (інсталятор його не перезаписує).
Докладніше: [docs/uk/radial-menu.md](docs/uk/radial-menu.md).

## Конфігурація: `~/.config/hw_customize/config.toml`

Створюється при першому запуску. Після змін виконайте `hwd reload`: при помилці побачите пояснення, а чинним лишиться попередній конфіг.

```toml
[keyboard.lighting]
effect = "static"            # static | breathe | cycle | wave | ripple | off
color = "#ff3ea5"
# brightness = 25            # 0..100; не задано = лишити як є
idle_off_after_secs = 60     # згасити підсвітку без активності (0 = ніколи)
# period_ms = 3000           # 200..5000, довше = повільніше (breathe/cycle/wave/ripple)
# intensity = 100            # 0..100 (breathe/cycle/wave/ripple)
# saturation = 100           # 0..100 (cycle/wave/ripple)
# form = "sine"              # breathe: sine square triangle sawtooth shark_fin exponential
# direction = "right"        # wave: right left up down center_out center_in
[keyboard.lighting.keys]     # окремі клавіші (імена: docs/uk/lighting.md)
# Esc = "#ff0000"

# Заряд на клавішах: клавіатура на 1..0, миша на F1..F4 (кожна клавіша = частка заряду)
[keyboard.battery]
# enabled = true
# keyboard_keys = ["1","2","3","4","5","6","7","8","9","0"]
# mouse_keys = ["F1","F2","F3","F4"]
# good / mid / low / charging / empty = "#rrggbb"   (понад 50% / 21-50% / до 20% / заряджання / порожні)

# Кнопки: gesture, haptic, smart_shift, middle, back, forward
[mouse.buttons.gesture]
on_press = { type = "command", cmd = "hyprctl dispatch workspace e+1" }
[mouse.buttons.haptic]
on_press = { type = "haptic", waveform = "completed" }   # або { type = "radial", menu = "actions" }

[haptic]
# level = 60                 # 0..100
[haptic.events]              # ім'я події -> хвиля
notification = "happy_alert"
error = "angry_alert"
success = "completed"
warning = "knock"
```

Хвилі: `sharp_state_change damp_state_change sharp_collision damp_collision subtle_collision happy_alert angry_alert completed square wave firework mad knock jingle ringing whisper_collision`.
Кнопки `smart_shift`, `middle`, `back`, `forward` працюють рідним способом, доки ви не задасте їм дію.

## Керування демоном

| Дія | Команда |
|---|---|
| Стан (пристрої, батарея) | `systemctl --user status hwd` |
| Логи наживо | `journalctl --user -u hwd -f` |
| Перезапуск | `systemctl --user restart hwd` |
| Перечитати конфіг | `hwd reload` або `systemctl --user reload hwd` |
| Тимчасово зупинити | `systemctl --user stop hwd` |
| Не запускати при вході | `systemctl --user disable hwd` |
| Запустити знову / увімкнути | `systemctl --user enable --now hwd` |
| Разовий огляд пристроїв | `hwd status` |
| Вібрація зі скрипта | `hwd event <ім'я>` (з `[haptic.events]`) або `hwd play <хвиля>` |

Зупинка демона будь-яким способом (stop, вихід із сесії, SIGTERM) повертає прошивці підсвітку клавіатури й кнопки миші,
тож пристрої поводяться як з коробки. Хуки Omarchy `battery-low` та `post-update` уже викликають `hwd event warning` / `success`.

## Логи і ресурси

Демон пише лише події (підключення, батарея, застосування налаштувань): близько 50 рядків за сесію. Діє ліміт 100 повідомлень за 30 с,
а розмір журналу обмежує journald (`SystemMaxUse`). Більше деталей: `RUST_LOG=debug`.
Анімована підсвітка шле кадр кожні 70 мс, що трохи витрачає акумулятор клавіатури; статична не шле нічого.

## Усунення проблем

- **Клавіатура темна чи дивна:** `systemctl --user restart hwd`. Аварійно без демона: `hwd lighting-static ffffff`, потім зупинити сервіс, щоб підсвітку взяла прошивка.
- **Немає доступу до hidraw:** перевірте udev-правило й перепідключіть ресивер.
- **Кнопка не реагує:** `hwd buttons`, `hwd buttons-test`; команду можна перевірити через `hwd action-test '<команда>'`.
- **«another hwd is already running»:** уже працює сервіс (або ручний `hwd run`).
- **Немає вібрації:** миша мусить бути підключена; `journalctl --user -u hwd -n 30`.
- **Кругове меню не відкривається:** `omarchy plugin list` має показувати `henaniomu.radial` як enabled; вручну: `omarchy-shell shell summon henaniomu.radial '{"cmd":"open","menu":"actions"}'`.

## Видалення

```bash
systemctl --user disable --now hwd      # зупинити й прибрати автозапуск
scripts/install.sh --uninstall          # + бінарники, unit, хуки, плагін, ярлик
rm -rf ~/.config/hw_customize           # (за бажанням) конфіг
sudo rm /etc/udev/rules.d/71-logitech.rules && sudo udevadm control --reload   # (за бажанням) права
```

Аварійно вбити: `systemctl --user kill -s KILL hwd` (сервіс підніметься сам; щоб не піднявся, спершу `stop`).

## Структура проєкту

```
crates/hidpp      протокол HID++ 2.0 (без I/O)          crates/config   схема конфігу, валідація
crates/transport  hidraw, пошук пристроїв, hotplug       crates/hwd      демон і його CLI
crates/web        hw_customize (axum + вбудований UI)    plugin/         плагін оболонки Omarchy (кругові меню)
packaging/        udev-правило, systemd unit, хуки       scripts/        install.sh, hw-keys
docs/             нотатки про протокол, English + docs/uk
```

Документація: [протокол](docs/uk/protocol.md), [підсвітка](docs/uk/lighting.md), [кнопки](docs/uk/buttons.md),
[кругове меню](docs/uk/radial-menu.md), [вібровідгук](docs/uk/haptic.md), [сервіс](docs/uk/service.md).
Розробка: `cargo fmt && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace`.
`hwd fx-test` та `hwd fx-probe` — діагностика, що пише в клавіатуру (спершу зупиніть сервіс).

## Ліцензія

[MIT](LICENSE).

## Плани

Не зроблено: макроси та профілі для окремих застосунків, пакет для AUR, англомовний веб-інтерфейс,
редагування пунктів кругового меню у веб-інтерфейсі.
