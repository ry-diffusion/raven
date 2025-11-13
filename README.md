# Raven
This is a application to manage CPU affinity for processes on Windows, aiming to optimize performance and efficiency by assigning processes to specific CPU cores based on predefined rules.

e.g all social networking apps to efficiency cores.


## build and run
```bash
cargo build --release
./target/release/raven.exe
```

## Configuration
Configuration is done via the `Raven.toml` file located in the same directory as the executable. You can specify target processes and their desired core types in this file.
```toml
[targets]
"Discord.exe" = ["Efficiency"]
```