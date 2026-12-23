<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/cover-dark.svg">
  <img alt="Earcup. Settings for Bose headphones, on Windows. No phone, no account." src="docs/cover-light.svg">
</picture>

Bose has an app for Android and iPhone, and none for Windows. Earcup is one. It talks to the headphones over the Bluetooth connection your PC already has, and saves every change on the headphones themselves.

**[Download the setup](https://github.com/yam333/Earcup/releases/latest/download/Earcup-Setup.exe)** for Windows 10 and 11, or see the [other ways to get it](#getting-it).

![A mode that blocks most of the outside, with the speakers standing in front of the listener](docs/modes.png)

Drag the waves to set how much of the outside you hear. Drag the speakers out of the earcups for immersive audio. Each mode has its own colors, which swap in dark mode.

![The equalizer in dark mode, with immersive audio in motion](docs/tone.png)

## What it controls

| Part | What you can do |
|---|---|
| Modes | Switch, make, edit, rename and delete them, and pick the ones the button steps through |
| Noise | Cancelling level, Wind Block, ActiveSense |
| Sound | Immersive audio and its front, equalizer, volume, Self Voice |
| Habits | Shortcut, auto-off, pause when taken off, answer when put on, voice prompts and their language |
| Devices | Connect, disconnect, remove, pair, stay on two at once |
| Headphones | Name, battery, firmware version, serial number, power off |

All of it works from the keyboard as well. Firmware updates and anything behind a Bose account still need the phone app.

## Will it work with mine?

Pair your headphones in Windows and open Earcup. It finds them by itself, asks what they support and leaves out the rest. If the connection drops, it comes back on its own.

| Model | So far |
|---|---|
| QuietComfort Ultra Headphones (1st gen) | Works. The Devices page and power off haven't been tried on a real pair yet. |
| QC Ultra 2nd gen, QC Ultra Earbuds 2nd gen, NC 700, QC 35 II | Only tried on simulated ones |
| Anything else in the Bose app | Should work at least in part |

If yours isn't the first row, [tell me how it went](https://github.com/yam333/Earcup/issues/new?template=my-model.yml).

It says "Line busy"? The headphones take one app at a time. Close the Bose app on your phone.

## Getting it

| Way | How |
|---|---|
| Setup | [Earcup-Setup.exe](https://github.com/yam333/Earcup/releases/latest/download/Earcup-Setup.exe) installs for your account, without an administrator password. Remove it in Windows Settings like any other app. |
| Portable | [Earcup.exe](https://github.com/yam333/Earcup/releases/latest/download/Earcup.exe) runs from wherever you put it and installs nothing. |
| Cargo | `cargo install --git https://github.com/yam333/Earcup earcup` |
| Source | See [below](#building-it). |

The downloads aren't signed, so Windows may say it protected your PC. *More info*, then *Run anyway* gets past that. GitHub builds them from the tagged source, which you can check with `gh attestation verify Earcup-Setup.exe --repo yam333/Earcup`.

## Building it

You need [Rust](https://rustup.rs) 1.95 or newer and the Visual C++ build tools.

```
git clone https://github.com/yam333/Earcup
cd Earcup
cargo run --release
```

No headphones around? `cargo run -- --demo` plays the part of a pair, and `--demo=earbuds`, `ultra2`, `nc700` or `qc35` of another one. `cargo test --workspace` doesn't need any either.

The setup is the same program. Give a copy of `earcup.exe` a name with "setup" in it and it opens as the installer.

## How it talks

The headphones listen on a serial port over Bluetooth. This switches them to Aware:

```
1f 03     05      02        01      00
address   start   2 bytes   mode 1  don't say it out loud
```

[`crates/bmap`](crates/bmap) turns bytes like these into values and back, and does nothing else, so you can use it in a project of your own. [`crates/earcup`](crates/earcup) is the app, with its windows written in [Slint](https://slint.dev).

Bose documents none of this. [bosectl](https://github.com/aaronsb/bosectl), [based-connect](https://github.com/Denton-L/based-connect), Blizzard by 0xkr4t0s, bossa by jeanpfs and docentYT's notes worked much of it out first.

## Kiwi

Earcup is free. If it spared you a trip to your phone:

<a href="https://buymeacoffee.com/yam333">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/coffee-dark.svg">
    <img alt="Buy me a kiwi" src="docs/coffee-light.svg">
  </picture>
</a>

## License

[MIT](LICENSE). Slint is used under its royalty-free license.

Earcup isn't made by or connected with Bose. Bose, QuietComfort and ActiveSense are trademarks of Bose Corporation.
