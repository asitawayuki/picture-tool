.PHONY: build build-cli build-gui build-frontend dev test test-core lint lint-css lint-frontend deny fmt typecheck test-frontend check clean install release

# 下の .cargo/config.toml の規則が先に来るので、既定のターゲットを明示する
.DEFAULT_GOAL := build

# Windows では libdav1d を scripts/setup-windows.ps1 が静的ライブラリにし、その場所を .cargo/config.toml
# （git 管理外）に書く（README「Windows での AVIF デコーダのビルド」）。cargo を呼ぶターゲットの前提にして、
# 初回とスクリプトの更新後に自動で走らせる。ほかの OS では空
ifeq ($(OS),Windows_NT)
SETUP := .cargo/config.toml
endif

.cargo/config.toml: scripts/setup-windows.ps1
	powershell -NoProfile -ExecutionPolicy Bypass -File scripts/setup-windows.ps1

# ローカルに固定インストールした Tauri CLI（gui-frontend の devDependency）
TAURI := $(CURDIR)/gui-frontend/node_modules/.bin/tauri

# デフォルト: 全ビルド
build: build-cli build-gui

# CLIバイナリのビルド
build-cli: $(SETUP)
	cargo build -p picture-tool

# GUIアプリのビルド（フロントエンド含む）
build-gui: $(SETUP) build-frontend
	cargo build -p picture-tool-gui

# フロントエンドのビルド
build-frontend:
	cd gui-frontend && bun run build

# GUI開発サーバー起動
dev: $(SETUP)
	cd gui && $(TAURI) dev

# 全テスト実行（core / cli / gui）
test: $(SETUP)
	cargo test --workspace

# coreライブラリのテストのみ
test-core: $(SETUP)
	cargo test -p picture-tool-core -- --nocapture

# Rust の lint（CI と同じ条件）
lint: $(SETUP)
	cargo fmt --all -- --check
	cargo clippy --workspace --all-targets -- -D warnings

# 生の色が src/styles/ の 2 ファイルの外に無いか（gui-frontend/stylelint.config.mjs）
lint-css:
	cd gui-frontend && bun run lint:css

# フロントエンドの lint（ESLint）と書式の検査（Prettier）。直すときは `make fmt`
lint-frontend:
	cd gui-frontend && bun run lint && bun run format:check

# 依存の既知の脆弱性・ライセンス・取得元（deny.toml）。`cargo install --locked cargo-deny` が要る
deny:
	cargo deny check

# フォーマット適用（Rust とフロントエンド）
fmt:
	cargo fmt --all
	cd gui-frontend && bun run format

# フロントエンドの型検査
typecheck:
	cd gui-frontend && bun run typecheck

# フロントエンドの単体テスト（純粋ロジックのみ。runes / DOM は Playwright 側）。
# 走査範囲は bunfig.toml の [test] root = "src" で src/ に限定してある
test-frontend:
	cd gui-frontend && bun test

# CI と同等の検証を一括実行
check: lint lint-css lint-frontend deny test typecheck test-frontend

# フロントエンド依存インストール
install:
	cd gui-frontend && bun install

# リリースビルド（CLI バイナリ + GUI のバンドル/インストーラ）
# GUI は `tauri build` を通す。cargo build だけだとバンドルが作られず、
# 「release」という名前と実態が食い違っていた（S6-L16）。
release: $(SETUP) build-frontend
	cargo build --release -p picture-tool
	cd gui && $(TAURI) build

# クリーンアップ
clean:
	cargo clean
	rm -rf gui-frontend/dist gui-frontend/node_modules
