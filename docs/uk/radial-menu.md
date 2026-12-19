# Кругові меню

[English](../radial-menu.md) | Українська

Кругове меню — це оверлей оболонки Omarchy (плагін `henaniomu.radial`, джерела в `plugin/henaniomu.radial/`).
Мишу обслуговує демон, а плагін малює меню й виконує обрану дію.

## Перебіг
1. **Натискання** кнопки з `type = "radial"`: демон виконує `omarchy-shell shell summon henaniomu.radial '{"cmd":"open","menu":"actions","tick":"...","choose":"..."}'`.
2. Плагін читає позицію курсора (`hyprctl cursorpos`) і показує меню навколо неї; рух миші підсвічує сектор у цьому напрямку
   (у центрі є мертва зона, там нічого не обирається). Кожна зміна сектора вібрує мишею (`tick`).
3. **Відпускання**: демон шле `{"cmd":"commit"}`. Плагін виконує підсвічений пункт (вібрація `choose`), повертає курсор туди, де він був, і закривається.
   Відпускання в центрі скасовує. Запобіжний таймер закриває меню, чиє відпускання загубилось, через 20 с.

Інша команда: `{"cmd":"cancel"}`. Запити в демоні йдуть по черзі, тож швидкий тап не доставить «commit» раніше за «open».

## Меню (`menus.json`)
```json
{
  "tick": "sharp_state_change", "choose": "completed",
  "actions": {
    "title": "Actions",
    "items": [
      { "id": "copy", "label": "Copy", "icon": "f018f", "exec": ["hw-keys", "copy"] },
      { "id": "close", "label": "Close window", "icon": "f05ad",
        "exec": ["hyprctl", "dispatch", "hl.dsp.window.close()"],
        "confirm": true, "danger": true, "confirmText": "Close the active window?" }
    ]
  },
  "switcher": { "title": "Switcher", "type": "switcher", "workspaces": 5, "apps": 8 }
}
```
- `icon` — кодова точка гліфа Material Design з Nerd Font; `exec` — масив argv (без shell); `confirm` показує картку підтвердження; `danger` фарбує її в червоний.
- Картка підтвердження закривається без дії через 5 с, по «Cancel» або по `Esc`.
- `switcher` будує два кільця з `hyprctl`: робочі столи блоку активного монітора (з кількістю вікон) і останні вікна з іконками застосунків.
- `tick` / `choose` угорі — значення за замовчуванням; значення від демона (з конфігу) мають пріоритет, а порожній рядок означає «без вібрації».
- Типове меню `actions` також відкриває історію буфера й вибір емодзі Omarchy (`omarchy.clipboard`, `omarchy.emojis`) і робить скріншот (`omarchy capture screenshot`).

## `hw-keys`
`scripts/hw-keys copy|paste|cut|selectall` шле комбінацію клавіш через Hyprland (`send_key_state`): `Ctrl+Shift+C/V` у терміналах (вікна з тегом `terminal`),
`Ctrl+C/V` в інших місцях, тож копіювання в терміналі ніколи не перерве запущений процес.

## Ручна перевірка
```bash
omarchy-shell shell summon henaniomu.radial '{"cmd":"open","menu":"actions"}'
omarchy-shell shell summon henaniomu.radial '{"cmd":"cancel"}'
```
Оболонка не завжди сама перечитує змінений QML; після правки плагіна виконайте `omarchy restart shell` (інсталятор робить це, коли файли змінились).
