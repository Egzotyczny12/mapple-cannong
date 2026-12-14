# Open Mapple for Redmi Note 9T (cannong)

[Tracker page](https://hackios.appaiproxy.com/device/redmi-note-9t)
Research fork for MT6853. No bootable cannong image exists here. The XML manifests still select upstream boards. Do not install their images on this phone. Unlocking or writing userdata can erase Android data.

See [hardware evidence, pinned references and plan](REFS.md) and [upstream instructions for other phones](UPSTREAM.md).

## Host diagnostics

Build with Cargo and run `cargo test`. Install the MIT-licensed op10tool and oneios-tool from the akshaynexus revisions in REFS.md. The dispatcher uses clap and delegates formats and transport to those tools. Set IOSPLUS10_ROOT to the absolute path of the matching checkout for live native logging. Its script configures a host network interface and can send time and keepalive packets.

Preview commands without contacting a phone.

```sh
cargo run -- --dry-run boot-log --file AREA.bin
cargo run -- --dry-run log --follow
cargo run -- --dry-run ctl bootlog
cargo run -- --dry-run panic --kc kernel.kc --kernel xnu.macho panic.txt
cargo run -- --dry-run panic --fetch --kc kernel.kc --kernel xnu.macho
cargo run -- --boot hosted --dry-run log --follow
cargo run -- --dry-run phone image-check
```

The hosted mode is for OneiOS reference sessions. It does not install OneiOS. Use matching kernel symbols for each capture. Never publish raw logs or vendor files.

Native panic fetch examines the decoded slots and selects the highest boot number marked PANIC. Hosted fetch sends the current xnuhost log to the symbolizer. A rotated session requires an archived capture. The temporary capture is removed when the command exits.
