# ZelriaEngine

**ZelriaEngine** is a proprietary, high-performance Minecraft: Bedrock Edition (BE) minigame server engine written from scratch in **Rust**.
Built exclusively to power the **Zelria** Minigame Network.

## Architecture

- **`src/raknet/`** — Scratch-built UDP RakNet transport layer (`UnconnectedPing`/`Pong`, Connection Handshake, `FrameSet` reliability & sequencing, `ACK`/`NACK`).
- **`src/protocol/`** — Bedrock Edition game protocol packet framing (`0xFE` batching, compression, login & play packets).
- **`src/game/`** — Minigame room & state machine framework (`Waiting` -> `Countdown` -> `InGame` -> `Ending`).
- **`src/config.rs`** — Server configuration (`zelria.toml`).

## Quick Start

```bash
cargo run --release
```
