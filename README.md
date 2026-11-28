# Mace

Rust 製ツール（Linux / macOS / Windows 対象、初期リリース v0.1.0）。

> プロダクト要求・技術設計の正本は `docs/` 配下で管理しています（`docs/README.md` 参照）。
> 現時点では Concept v1.0 / Technical Design v1.0 Final の入力資料が未提供のため、
> 実装は開始していません。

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
