# Lavka

A software store for Linux that is as handy with a gamepad as with a mouse and a keyboard. One window for pacman, the AUR and Flatpak: a program is one card, wherever it comes from. Rust and egui, MIT. In English and Russian, by the system's language.

![The first page](docs/home.png)

## Install

Arch Linux and its kin (CachyOS, EndeavourOS, Manjaro…): take the package from [Releases](https://github.com/sendement/lavka/releases), then

```
sudo pacman -U lavka-*-x86_64.pkg.tar.zst
```

For programs from Flathub `flatpak` is needed, for the AUR `base-devel` and `git`. The desktop has to have a polkit agent, the window that asks for the password; every large desktop has one.

SteamOS: only Flatpak, as its system is read-only.

NixOS support is in the code and being tried out; it isn't announced yet.

## What it does

- shelves of chosen programs, categories, search in English and Russian by the name or by what a thing is for ("browser", "torrent")
- installs, updates and removes, one by one or as a basket; shows what goes and can be stopped
- where a program is in a few stores, you choose which one it comes from
- **pacman**: only the whole system is updated, never one package alone. Before a removal it is shown what goes along; what the system can't do without isn't removed
- after an update it is checked that the boot images came out whole; if not, you are told before you restart, and they can be built anew
- **AUR**: the build script is shown before anything is run, on an update what changed in it; lines worth a look are marked. It is built by `makepkg` from exactly what was shown
- **Flatpak**: Flathub is connected for you alone, so no password is asked
- "Remove what is not needed": packages and runtimes left behind, as a list to mark. What may be of use by itself isn't marked

![A program's page](docs/page.png)

Everything that changes the system goes through the system's own tools (`pacman` by `pkexec`, `flatpak`, `makepkg`); Lavka never sees the password.

The AUR isn't checked by anyone: read the scripts, or switch the AUR off in the settings.

## Buttons

| Gamepad | Keyboard | |
| --- | --- | --- |
| D-pad, stick | arrows | walk |
| A | Enter | open, press |
| B | Esc | back; at a section's root: the side panel |
| X | Insert | into the basket and out of it |
| Y | Ctrl+F, or just type | search |
| LB / RB | Tab | sections |
| LT / RT | Page Up / Page Down | by shelves, by pages |
| Menu | F2 | basket |
| View | F3 | packages besides programs; mark all |
| | F11 | full screen |

## Network

Lavka asks Flathub (catalogue, pictures), your pacman mirrors and aur.archlinux.org. From the AUR the list of all packages is taken once a day, so it isn't told what you have installed. No telemetry.

## Build

```
cargo run --release
```

`packaging/arch/build.sh` makes the Arch package. `LAVKA_DRY_RUN=1` only pretends to install.

## Licences

Lavka: [MIT](LICENSE). Icons: [Lucide](https://lucide.dev), [ISC](assets/icons/LICENSE). Names and icons of the programs belong to their owners.
