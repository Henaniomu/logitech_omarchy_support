# MX Master 4: вібровідгук (haptic)

[English](../haptic.md) | Українська

`hwd haptic` (читання), `hwd haptic-play <name|id|all>` (пряме відтворення без демона).

## Протокол HAPTIC (0x19b0), перевірено на залізі
- `fn0` capabilities: байти 4..8 = маска хвиль (u32 BE); тут `0x08007fff` = 16 хвиль (id 0x00..0x0e, 0x1b).
- `fn1` getConfig: `[enabled, level 0..100, flags]`; зараз `01 3c 00` = увімкнено, рівень 60.
- `fn2` setConfig: `[enabled, level]` (вимкнення: `[00 32]`).
- `fn4` play: `[waveform id]`. Відповідь за ~15-20 мс, коли миша прокинута; сплячу мишу треба будити повторами (до ~2 с).
- Хвилі: sharp_state_change, damp_state_change, sharp_collision, damp_collision, subtle_collision, happy_alert, angry_alert, completed, square, wave, firework, mad, knock, jingle, ringing, whisper_collision.

## Події (конфіг `[haptic.events]`)
Ім'я події -> хвиля. Запуск: `hwd event <name>` (через сокет `$XDG_RUNTIME_DIR/hw_customize.sock`) або `hwd play <waveform>`.
Захист від шторму: не частіше ніж раз на 70 мс. Вібрація виконується окремою задачею і не блокує демона.
Також: кнопка миші може вібрувати: `on_press = { type = "haptic", waveform = "completed" }`.

## Прив'язка до Omarchy
Сповіщення Omarchy обробляє власний демон Quickshell (не mako), хука «на сповіщення» немає. Родні хуки подій:
- `battery-low.d/50-hw-customize-haptic` -> подія `warning`
- `post-update.d/50-hw-customize-haptic` -> подія `success`
Встановлено через `omarchy hook install <подія> packaging/omarchy-hooks/50-hw-customize-haptic`. Скрипт мовчить і завершується з кодом 0, якщо `hwd` не встановлений або не запущений.
Можливі наступні: `post-boot.d`, `theme-set.d`; вібрація на довільні сповіщення потребує спостереження за D-Bus `org.freedesktop.Notifications` (опційно, з фільтрами за застосунком/терміновістю).
Хуки встановлює `scripts/install.sh`.
