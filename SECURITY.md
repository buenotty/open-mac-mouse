# Security

Open Mac Mouse needs Accessibility access, which lets a process read and inject input. These properties matter:

- The event tap only subscribes to the scroll wheel and the middle and side buttons. It never sees the keyboard or the left and right buttons.
- Release builds are signed with the hardened runtime, which blocks library injection through `DYLD_` variables.
- Settings values are validated on load, and button actions come from a fixed list.
- External programs are started by absolute path, without a shell.
- The only network request is the optional update check.

Release builds are ad-hoc signed and not notarized. If that matters to you, build from source.

## Reporting a vulnerability

Please use [private vulnerability reporting](https://github.com/buenotty/open-mac-mouse/security/advisories/new) instead of a public issue.
