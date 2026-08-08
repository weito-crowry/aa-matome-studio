# aa-matome-studio

掲示板HTMLの取得・SQLite取り込み・スレッド整理・エピソード編集・静的サイト生成を一つにまとめたローカルデスクトップアプリです。旧 `aa-matome-tools` は移行元として読み取れますが、Pythonコードへの実行時依存はありません。

```text
Raw HTML = 原本 / SQLite = 編集状態 / JSON = Import・Export / HTML = Build Artifact
```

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

プロジェクトは任意のフォルダーに作成され、`aa-matome.sqlite3`、`raw/objects/`、`site/`、`exports/` を持ちます。SQLiteはversioned migrationで更新され、接続ごとにforeign keys・WAL・busy timeout等を設定します。

## Features

- Project作成・再open・site title・recent project
- Index URL preview、filter付きdownload、SHA-256 CAS、Rust HTML parser/ingest
- Thread filter/reorder、投稿のページング・virtualize・substring検索
- Episode CRUD、range materialize、投稿追加・削除・reorder・include/header・一括操作
- 旧project scan、JSON directory明示選択、DB/JSON/raw移行レポート
- atomic static site build、preview、default browserでopen

## Validation

```powershell
npm run lint
npm run test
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

実データ移行smoke testは、旧projectを変更せず一時projectへ取り込みます。

```powershell
$env:AA_LEGACY_PROJECT = "D:\path\to\legacy-project"
Push-Location src-tauri
cargo test --test real_legacy_smoke -- --ignored --nocapture
Pop-Location
```

## License

MIT License。詳細は [LICENSE](LICENSE) を参照してください。
