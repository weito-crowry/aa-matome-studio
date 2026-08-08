# aa-matome-studio

新規デスクトップアプリの開発スケルトンです。旧 `aa-matome-tools` は仕様参照用のレガシー成果物として扱い、このアプリの実行時依存にはしません。

## Technology

- Tauri 2
- React 19
- TypeScript（strict mode）
- Vite 7
- Rust stable（MSVC target）
- SQLite（`rusqlite`、bundled SQLite）

## Requirements

Windows 11 x64 での開発を前提とします。

- Node.js 22.14.0 以上（npm 11.6.2 で検証済み。既存の LTS 系を利用）
- Rust stable toolchain（rustup 管理）
- `rustfmt` と `clippy`
- Microsoft C++ Build Tools の C++ toolchain（`cl.exe`）
- Windows SDK（10.0.22621.0 以上）
- Microsoft Edge WebView2 Runtime
- VS Code（推奨拡張は `.vscode/extensions.json` を参照）

Visual Studio IDE を開発手順の前提にはしません。Rust は `x86_64-pc-windows-msvc` を使用します。

## Development

```powershell
npm install
npm run tauri dev
```

## Project structure

```text
src/
├── components/
├── pages/
├── features/
├── lib/
└── types/
src-tauri/src/
├── domain/
├── application/
├── infrastructure/
└── commands/
```

Frontend の責務別ディレクトリは、機能追加時に必要なファイルから作成します。Rust 側には SQLite 接続の最小スモークテストだけを用意しており、業務スキーマはまだ定義していません。

## Validation

```powershell
npm run lint
npm run build

Push-Location src-tauri
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test
Pop-Location
```

## Production build

```powershell
npm run tauri build
```

## Scope of this wave

この Wave では開発環境、プロジェクトスケルトン、品質管理基盤、SQLite の接続確認だけを対象とします。ダウンロード、HTML parser、import/export、エピソード編集、サイト生成、本格的な UI や業務 DB schema は次の Wave 以降で実装します。
