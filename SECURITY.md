# Security Policy

## Supported Versions

| Version | Supported |
| :--- | :--- |
| `0.1.x` | Yes |

## Security Architecture Notes

- Orvyn uses a Windows low-level mouse hook (`WH_MOUSE_LL`) solely to observe trigger button press/release timing and cursor deltas while the gesture is active. It does not capture keyboard passwords or window contents outside explicit action recording inside the Settings window.
- Configured actions execute explicitly via validated virtual-key synthesis (`SendInput`), Windows `CreateProcessW` (with explicit argument quoting), or `ShellExecuteW` for user-configured URLs/targets.
- Configuration migration backs up original files before atomic writes and leaves unknown future schema versions untouched.

## Reporting a Vulnerability

Please **do not** open public GitHub issues for suspected security vulnerabilities.

Instead, please report security issues privately using GitHub Security Advisories:

- <https://github.com/siddiqui-furqan/Orvyn/security/advisories/new>

Include a clear description, reproduction steps, affected version/edition (Portable or Installer), and any relevant configuration details.
