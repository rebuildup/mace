# Mace Native Binding Fixture

Native Binding 実測（M0）でハーネスに操作させる独立した小規模題材。製品コードではない。fixture の版は mace リポジトリの commit SHA で固定する。

## 構成

- `tasks/` — ハーネスが読み書きするタスクファイル群（markdown）
- `verify.sh` — fixture 状態の健全性を確認する POSIX shell スクリプト

## 使い方

probe 実行時の作業ディレクトリとしてこのディレクトリを指定する。各 run は `verify.sh` が PASS する状態から開始すること（必要なら `git checkout -- .` で初期化）。

```sh
experiments/native-binding/fixture/verify.sh
```
