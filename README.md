# dupfinder
Rust application finding duplicate files. Builds a standalone exe, no need for admin installation.

## Build in Ubuntu
```bash 
sudo apt install build-essential
cargo build --release
```

## Build for Windows in Ubuntu
```bash 
sudo apt install mingw-w64
rustup target add x86_64-pc-windows-gnu
cargo build --release --target x86_64-pc-windows-gnu
```

## Build in Windows
Install `rustup` and run `cargo build --release`

## Download binary
[Windows](https://drive.google.com/file/d/1CIP2_MzO0VHCpiWtaF7iQX7wzzJ-dNmC/view?usp=sharing)
[Linux](https://drive.google.com/file/d/1h2cDyALIl6qt08xpNxFrRw2uB7YGJ6pP/view?usp=sharing)

