$ErrorActionPreference = "Stop"
Get-Process -Name "Oxify" -ErrorAction SilentlyContinue | Stop-Process -Force
cargo build --release -p oxify
