# Автозапуск (systemd user service)

[English](../service.md) | Українська

Встановлення: `scripts/install.sh` (збірка, `~/.local/bin/hwd`, `~/.config/systemd/user/hwd.service`, хуки Omarchy, плагін кругових меню, `enable --now`). Видалення: `scripts/install.sh --uninstall` (конфіг лишається). Скрипт не викликає sudo; якщо немає udev-правила, друкує команду.

## Керування
- `systemctl --user status hwd`: у рядку Status видно пристрої та батарею.
- `journalctl --user -u hwd -f`: логи; `systemctl --user restart hwd`: перезапуск; `kill -HUP $(systemctl --user show hwd -p MainPID --value)` або restart: перечитати конфіг.
- Оновлення бінарника: `scripts/install.sh` (він зупиняє сервіс, ставить новий, запускає).

## Як влаштовано
- `Type=notify`: демон шле READY, STOPPING і STATUS; `WatchdogSec=60`: завислий демон перезапускається.
- `Restart=on-failure`: аварія, SIGKILL, watchdog відновлюються за 2 с; застарілий сокет очищається. Подвійний запуск відхиляється (single-instance), не викликаючи петлі перезапусків.
- `WantedBy=graphical-session.target`: стартує з робочим столом Hyprland.
- Зупинка (SIGTERM) віддає прошивці підсвітку клавіатури й кнопки миші.
- Команди кнопок виконуються як окремі transient-юніти (`systemd-run --user --slice=app.slice`), тож перезапуск `hwd` їх не вбиває. Змінну `HYPRLAND_INSTANCE_SIGNATURE` демон визначає сам з `$XDG_RUNTIME_DIR/hypr/` на кожен запуск, тому `hyprctl` працює і після перезапуску Hyprland. Перевірка: `hwd action-test '<команда>'`.
- Журнал: без кольорів і часових міток (їх додає journald).
