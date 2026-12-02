# shogi-ai の開発ゲートと測定の実行入口。
#
# 使い分けと判断は AGENTS.md の「テスト」節が正で、この Makefile は
# その機械化できる部分（コマンドの実行、所要時間の計測と警告、
# cargo-mutants の呼び出し）だけを担います。

CARGO_DIR := rust

# rustup で入れた cargo を、呼び出し側の PATH によらず使えるようにする
export PATH := $(HOME)/.cargo/bin:$(PATH)

.PHONY: check fmt fmt-check clippy test test-lib test-board test-evaluate test-search test-nnue mutants

## コミット前ゲート一式（整形チェック・静的解析・テスト全体）
check: fmt-check clippy test

## 整形を適用する
fmt:
	cd $(CARGO_DIR) && cargo fmt

## 整形の差分がないか確認する
fmt-check:
	cd $(CARGO_DIR) && cargo fmt --check

## 静的解析（警告ゼロ）
clippy:
	cd $(CARGO_DIR) && cargo clippy --all-targets -- -D warnings

## テスト全体
test:
	cd $(CARGO_DIR) && cargo test

## lib テスト（30秒予算の監視つき）
## 超過は警告のみ: 所要時間は実行環境の負荷でも変わるため、
## ゲート自体は落とさない。恒常的に超える場合はプロパティの
## 標本化で収める（AGENTS.md の「テスト」節）。
test-lib:
	@start=$$(date +%s); \
	cd $(CARGO_DIR) && cargo test --lib; status=$$?; \
	elapsed=$$(( $$(date +%s) - start )); \
	echo "lib テスト所要時間: $${elapsed}s（予算 30s）"; \
	if [ $$elapsed -gt 30 ]; then \
		echo "警告: lib テストが 30 秒予算を超えています。プロパティの標本化を検討してください。"; \
	fi; \
	exit $$status

## モジュール単位のテスト（編集中の確認用）
test-board:
	cd $(CARGO_DIR) && cargo test --lib board::

test-evaluate:
	cd $(CARGO_DIR) && cargo test --lib evaluate::

test-search:
	cd $(CARGO_DIR) && cargo test --lib search::

test-nnue:
	cd $(CARGO_DIR) && cargo test --lib nnue::

## ミューテーションテスト（対象ファイル必須、1ファイルずつ）。
## 例: make mutants FILE=src/search.rs OUT=~/workspace/diag/mutants-out-search-20261202
## OUT を省略すると cargo-mutants の既定の出力先（rust/mutants.out）を使う。
## 実行する機会の決まりは AGENTS.md の「テスト」節を見ること。
mutants:
	@test -n "$(FILE)" || { echo "使い方: make mutants FILE=src/<ファイル>.rs [OUT=<出力先>]"; exit 1; }
	cd $(CARGO_DIR) && cargo mutants --file $(FILE) $(if $(OUT),--output $(OUT),)
