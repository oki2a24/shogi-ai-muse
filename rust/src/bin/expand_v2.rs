//! v1重みを特徴量版v2へ関数保存的に拡張するツール。
//!
//! 使い方: expand_v2 <入力重みJSON> <出力重みJSON>
//! 拡張直後の評価は全局面で入力重みと完全一致する（持ち駒の
//! 上限超バケットは従来上限行の複製、手番特徴行はゼロ）。
//! ラウンド56の学習初期値（Lv22重みの拡張）に使う。

use shogi_ai_rs::nnue::Network;

/// エントリポイント。入力重みを拡張して出力へ保存する。
fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 3 {
        eprintln!("使い方: expand_v2 <入力重みJSON> <出力重みJSON>");
        std::process::exit(2);
    }
    let net = Network::load(&args[1]).expect("重みを読み込めません");
    let expanded = net.expand_to_v2();
    expanded.save(&args[2]).expect("重みを保存できません");
    println!(
        "expanded: {} -> {} rows, l1={}",
        net.input_dim(),
        expanded.input_dim(),
        expanded.l1()
    );
}
