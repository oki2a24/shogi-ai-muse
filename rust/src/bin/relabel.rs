//! 既存の教師データの局面に、より深い探索でラベルを付け直すツール。
//!
//! 学習目標が「深い探索の評価値そのもの」になるよう、result には
//! 深い評価値の勝率換算値を入れる（train の target_score は score と
//! result を半々に混ぜるため、result = sigmoid(score/400) と置くと
//! 目標はほぼ score に戻る。gen の augment と同じ流儀）。
//!
//! 使い方:
//!   relabel --data base.jsonl --out deep.jsonl --nodes 100000 \
//!       --offset 0 --limit 30000 [--weights nnue_weights.json] [--f32]
//!
//! --weights を与えると NNUE 評価器でラベル付けする（既定は
//! 尾部量子化＝Lv6 相当、--f32 で f32 推論）。省略時は手作り評価。

use std::io::Write;

use shogi_ai_rs::board::Board;
use shogi_ai_rs::nnue::SCORE_SCALE;
use shogi_ai_rs::search::Searcher;

/// 引数から --キー 値 の値を取り出す。
fn arg(args: &[String], key: &str, default: &str) -> String {
    let mut i = 0;
    while i + 1 < args.len() {
        if args[i] == key {
            return args[i + 1].clone();
        }
        i += 1;
    }
    default.to_string()
}

/// シグモイド関数。
fn sigmoid(x: f64) -> f64 {
    if x < -60.0 {
        0.0
    } else if x > 60.0 {
        1.0
    } else {
        1.0 / (1.0 + (-x).exp())
    }
}

/// JSONLの1行から "sfen" の値を取り出す（SFENに引用符は含まれない）。
fn extract_sfen(line: &str) -> Option<String> {
    let key = "\"sfen\": \"";
    let start = line.find(key)? + key.len();
    let end = line[start..].find('"')? + start;
    Some(line[start..end].to_string())
}

/// エントリポイント。局面ごとに深い探索を行い、新しいラベルで書き出す。
fn main() {
    let args: Vec<String> = std::env::args().collect();
    let data_path = arg(&args, "--data", "");
    let out_path = arg(&args, "--out", "deep.jsonl");
    let nodes: u64 = arg(&args, "--nodes", "100000").parse().unwrap();
    let offset: usize = arg(&args, "--offset", "0").parse().unwrap();
    let limit: usize = arg(&args, "--limit", "30000").parse().unwrap();

    let text = std::fs::read_to_string(&data_path).unwrap();
    let mut out = std::fs::File::create(&out_path).unwrap();
    let mut searcher = Searcher::default();
    let weights = arg(&args, "--weights", "");
    if !weights.is_empty() {
        let quantized_tail = !args.iter().any(|a| a == "--f32");
        searcher
            .load_nnue(&weights, quantized_tail)
            .expect("NNUE重みの読み込みに失敗しました");
    }
    let mut done = 0usize;
    for line in text.lines().skip(offset) {
        if done >= limit {
            break;
        }
        let Some(sfen) = extract_sfen(line) else {
            continue;
        };
        let mut board = Board::from_sfen(&sfen);
        let (best, score) = searcher.search_bestmove(&mut board, 64, None, Some(nodes));
        if best.is_none() {
            continue;
        }
        let sente_score = score * board.turn as i32;
        let result = sigmoid(sente_score as f64 / SCORE_SCALE);
        writeln!(
            out,
            "{{\"sfen\": \"{sfen}\", \"score\": {sente_score}, \"result\": {result:.6}}}"
        )
        .unwrap();
        done += 1;
        if done.is_multiple_of(500) {
            eprintln!("{done} positions relabeled");
        }
    }
    eprintln!("done: {done} positions -> {out_path}");
}
