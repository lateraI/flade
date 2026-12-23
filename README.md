# flade - fast flac decoder
`flade` is an experimental flac decoder focused on
pure performance.

## usage
Run directly:

```sh
cargo run --release -- file.flac
```

To build:
```sh
cargo build --release
```

Builds are cached with [kache](https://kunobi.ninja/kache) through `.cargo/config.toml`.
