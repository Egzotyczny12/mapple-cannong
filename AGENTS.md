## iOSOnAnd tracker

Target Xiaomi Redmi Note 9T M2007J22G (cannong). Repo Egzotyczny12/mapple-cannong, page https://hackios.appaiproxy.com/device/redmi-note-9t. Verify the external CLI SHA-256 against REFS.md before use and review changes. Follow the installed tracker skill (latest at https://hackios.appaiproxy.com/SKILL.md) at .claude/skills/iosonand-tracker/SKILL.md. Read ~/.config/iosonand/agent-prefs.json and ask once about missing preferences for tracker updates and release posts (auto, ask, off). Respect each preference after boots and releases. Always show the file and caption and obtain approval before uploading any photo or video. Support claims with public logs, captures or pushed documentation. Leave unproven results unknown. Never publish personal information, credentials, firmware or vendor files. Always ask before wiping or flashing.

## Implementation

Prefer existing crates.io libraries for standard formats and protocols. Reuse reviewed, revision-pinned upstream Rust libraries through Cargo for project-specific features. Call op10tool and oneios-tool for existing operations. Keep new host commands in cannongctl. Check licenses, preserve notices and credit dependencies. Write new logic in Rust except where XNU, IOKit, existing patches or vendor ABIs require C or C++. Keep Python confined to local development scripts.

## Phone operation constraint

Do not prepare, send, or boot any image, and do not flash or write anything to the phone. Keep work to source, research, and host-side tooling. If the phone is in fastboot, leave it there; the only permitted fastboot command is `fastboot reboot` to return it to recovery. This explicit constraint overrides any earlier test-boot or diagnostic-image suggestion.
