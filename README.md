# Mace

独立したエージェントの自走能力を支える基盤。Marker・所有権・有限の任期を通じ、ネイティブ能力を維持しながら秩序ある協調を実現する。Rust / Linux / macOS / Windows / 初期リリース v0.1.0。

> プロダクト要求・技術設計の正本は `docs/` 配下で管理しています（`docs/README.md` 参照）。
> [Concept v1.0](docs/concept/CONCEPT-v1.0.md) / [Technical Design v1.0 Final](docs/design/TECHNICAL-DESIGN-v1.0.md) を設計基準とします。M0の実機検証前であり、製品機能は未実装です。

## Development

```sh
mise run setup   # 依存取得 + build
mise run test    # テスト
mise run lint    # fmt --check + clippy -D warnings
mise run build   # release build
```

Toolchain は `rust-toolchain.toml`（rustup）で固定。task 入口は `mise.toml`。
品質ゲートの定義は `quality/profile.yaml`。

AI agent 向けの作業規約・Skill 一覧は `AGENTS.md` を参照。
