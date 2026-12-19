# Autostart (systemd user service)

English | [Українська](uk/service.md)

Install: `scripts/install.sh` (build, `~/.local/bin`, `~/.config/systemd/user/hwd.service`, Omarchy hooks, radial-menu plugin, `enable --now`).
Remove: `scripts/install.sh --uninstall` (the config stays). The script never calls sudo; if the udev rule is missing it prints the command.

## Control
- `systemctl --user status hwd`: the Status line shows devices and battery.
- `journalctl --user -u hwd -f`: logs; `systemctl --user restart hwd`: restart; `hwd reload` (or restart): re-read the config.
- Updating: run `scripts/install.sh` again (it stops the service, installs the new binary, starts it).

## How it is built
- `Type=notify`: the daemon sends READY, STOPPING and STATUS; `WatchdogSec=60` restarts a hung daemon.
- `Restart=on-failure`: a crash, SIGKILL or watchdog recovers in 2 s; a stale socket is cleaned up. A second instance is refused (single instance) without a restart loop.
- `WantedBy=graphical-session.target`: starts with the desktop session.
- Stopping (SIGTERM) gives the keyboard lighting and the mouse buttons back to the firmware.
- Button commands run as separate transient units, so a restart of `hwd` does not kill them.
- The journal has no colours or timestamps (journald adds them); a rate limit of 100 messages per 30 s protects it.
