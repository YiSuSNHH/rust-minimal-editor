# Rust Minimal Editor

**English** · [Tiếng Việt](README.vi.md)

**A small code editor for Linux. Open it and type: no modes, no plugins to set up.**

![Editing Rust code with the file explorer open](assets/editor.png)

## Why use it

- **Ready when it opens.** Tabs, split editing, multiple cursors, quick open and folder search are built in.
- **Understands your code.** Completion, errors, quick fixes and go to definition for Rust, TypeScript, JavaScript and PHP, using the language servers you already have.
- **Careful with your files.** Saves are atomic, the editor warns you when another program changed a file, and undo still works after a restart.
- **Yours to change.** Almost every shortcut can be reassigned, and settings are plain text files.
- **One program file of about 14 MB**, written in Rust with [egui](https://github.com/emilk/egui). It does not embed a browser.

| Quick open | Split editing |
| --- | --- |
| ![Quick open finding a file by part of its name](assets/quick-open.png) | ![Two files side by side](assets/split.png) |

## Install

Linux first. macOS and Windows are planned, and do not work yet.

### Download

Needs a 64-bit Intel or AMD computer, X11 or XWayland, and glibc 2.35 or newer, such as Ubuntu 22.04, Debian 12 or Fedora 36.

1. Get the `.tar.gz` file from [Releases](https://github.com/YiSuSNHH/rust-minimal-editor/releases).
2. Unpack it and run the installer:

```sh
tar xzf rust-minimal-editor-*-x86_64-linux.tar.gz
cd rust-minimal-editor-*-x86_64-linux
./install.sh
```

This installs for your user only, in `~/.local`, and adds a menu entry. `./uninstall.sh` removes it. To check the download first, get the `.sha256` file too and run `sha256sum -c *.sha256`.

### Build from source

Needs Rust 1.92 or newer.

```sh
git clone https://github.com/YiSuSNHH/rust-minimal-editor
cd rust-minimal-editor
make install
```

### Optional programs

| Program | Used for |
| --- | --- |
| `git` | Marks for changed files in the explorer |
| `gio` | Moving deleted files to the trash |
| `fc-list`, `fc-match` | Choosing a font |
| `rust-analyzer`, `vtsls`, `phpactor` | Code features for Rust, TypeScript and JavaScript, PHP |

## Use

```sh
rust-minimal-editor             # continue where you stopped
rust-minimal-editor .           # open this folder
rust-minimal-editor notes.md    # open or create a file
```

The interface is in English, or in Vietnamese when that is your system language. You can change it in the settings.

| Key | Action |
| --- | --- |
| `Ctrl+P` | Open a file by name |
| `Ctrl+Shift+F` | Search in the folder |
| `Ctrl+F`, `Ctrl+R` | Find, replace |
| `Alt+1` | File explorer |
| `Alt+J` | Select the next same text |
| `Ctrl+D`, `Ctrl+/` | Duplicate, comment |
| `F12` | Go to definition |
| `Ctrl+Space`, `Ctrl+.` | Completion, quick fixes |
| `Ctrl+Shift+V` | Preview Markdown or SVG |
| `Ctrl+,` | Settings and all shortcuts |

Drag a tab to the edge of the text to split the window. Language servers stay off until you turn them on for a folder in the status bar, because a server can run code from that folder.

For file icons, copy a VS Code icon theme folder, such as Material Icon Theme, into `~/.config/rust-minimal-editor/extensions/` and restart.

## Not there yet

Dark theme, line wrapping, replace across a folder, renaming in the explorer, and a built-in terminal (`` Ctrl+` `` opens your own).

## Help and contributing

Report a problem in [Issues](https://github.com/YiSuSNHH/rust-minimal-editor/issues) with your Linux distribution, the output of `rust-minimal-editor --version`, and the steps that cause it.

Development happens in a separate repository, and each release is copied here. Accepted pull requests are added there and appear in the next release. `make test` and `make clippy` run all checks. Code comments are in Vietnamese.

## License

[MIT](LICENSE). Libraries and fonts inside the program keep their own licenses, listed in [THIRD_PARTY_LICENSES.txt](THIRD_PARTY_LICENSES.txt).
