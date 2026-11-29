//! 教師データからNNUEの重みを学習するツール（Rust版）。
//!
//! 各レコードの目標は、探索評価値が示す勝率と実際の勝敗を半々に
//! 混ぜたものを、評価値の物差し（尺度400のロジット）へ戻して作る。
//! データを学習用と検証用に分け、エポックごとに両方の誤差を表示
//! しながら学習する。保存するのは最終エポックの重みではなく、
//! 検証誤差が最小だったエポックの重み（過学習の回避）。
//! Python版 tools/train.py と同じ手順。
//!
//! 使い方:
//!   train --data base.jsonl --data augmented.jsonl \
//!       --epochs 20 --out nnue_weights.json
//!
//! --raw-score を付けると、目標を探索評価値そのものにする（勝率への
//! 変換とクランプをしない）。深い探索で付け直したラベルのように、
//! 評価値の尺度をそのまま学習したい場合に使う。詰みスコア級の
//! サンプル（|score| >= 10000）は評価値ではなく詰み手数なので除く。
//! --init 重みJSON を付けると、その重みから学習を始める（微調整）。
//! 生スコア目標は誤差が大きくランダム初期化では活性化が死にやすい
//! ため、学習済みの重みから小さい学習率で尺度だけを伸ばす用途を想定。

use shogi_ai_rs::board::Board;
use shogi_ai_rs::nnue::{extract_features, Network, Rng, SCORE_SCALE};

/// 引数から --キー 値 の値を取り出す（複数指定は data 用に別途処理）。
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

/// 引数から --data の値をすべて取り出す。
fn arg_all(args: &[String], key: &str) -> Vec<String> {
    let mut values = Vec::new();
    let mut i = 0;
    while i + 1 < args.len() {
        if args[i] == key {
            values.push(args[i + 1].clone());
        }
        i += 1;
    }
    values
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

/// 探索評価値と勝敗から、目標スコア（評価値の物差し）を作る。
fn target_score(score: f64, result: f64) -> f64 {
    let p = (0.5 * sigmoid(score / SCORE_SCALE) + 0.5 * result).clamp(0.02, 0.98);
    SCORE_SCALE * (p / (1.0 - p)).ln()
}

/// JSONLの1行から数値フィールドを取り出す。
fn extract_number(line: &str, key: &str) -> Option<f64> {
    let pattern = format!("\"{key}\": ");
    let start = line.find(&pattern)? + pattern.len();
    let token: String = line[start..]
        .chars()
        .take_while(|c| c.is_ascii_digit() || matches!(c, '-' | '+' | '.' | 'e' | 'E'))
        .collect();
    token.parse().ok()
}

/// JSONLの1行から "sfen" の値を取り出す。
fn extract_sfen(line: &str) -> Option<String> {
    let key = "\"sfen\": \"";
    let start = line.find(key)? + key.len();
    let end = line[start..].find('"')? + start;
    Some(line[start..end].to_string())
}

/// JSONLファイルを (特徴量列, 目標スコア) の列に変換する。
///
/// raw_score が真なら目標は探索評価値そのものとし、詰みスコア級の
/// サンプルは目標が評価値の尺度でないため除外する。偽なら従来通り
/// 探索評価値と勝敗を混ぜた目標を作る。
fn load_samples(path: &str, raw_score: bool) -> Vec<(Vec<u32>, f64)> {
    let text = std::fs::read_to_string(path).unwrap();
    let mut samples = Vec::new();
    for line in text.lines() {
        let (Some(sfen), Some(score), Some(result)) = (
            extract_sfen(line),
            extract_number(line, "score"),
            extract_number(line, "result"),
        ) else {
            continue;
        };
        let target = if raw_score {
            if score.abs() >= 10000.0 {
                continue;
            }
            score
        } else {
            target_score(score, result)
        };
        let board = Board::from_sfen(&sfen);
        samples.push((extract_features(&board), target));
    }
    samples
}

/// スライスをシャッフルする（Fisher-Yates法）。
fn shuffle<T>(values: &mut [T], rng: &mut Rng) {
    if values.len() < 2 {
        return;
    }
    for i in (1..values.len()).rev() {
        let j = rng.below(i + 1);
        values.swap(i, j);
    }
}

/// エントリポイント。引数を読み、学習して重みを保存する。
fn main() {
    let args: Vec<String> = std::env::args().collect();
    let data_paths = arg_all(&args, "--data");
    let epochs: usize = arg(&args, "--epochs", "20").parse().unwrap();
    let lr0: f64 = arg(&args, "--lr", "0.1").parse().unwrap();
    let seed: u64 = arg(&args, "--seed", "7").parse().unwrap();
    let out_path = arg(&args, "--out", "nnue_weights.json");
    let raw_score = args.iter().any(|a| a == "--raw-score");

    let mut rng = Rng::new(seed);
    let mut samples = Vec::new();
    for path in &data_paths {
        samples.extend(load_samples(path, raw_score));
    }
    shuffle(&mut samples, &mut rng);
    let holdout: Vec<(Vec<u32>, f64)> =
        samples.iter().step_by(10).cloned().collect();
    let mut train: Vec<(Vec<u32>, f64)> = samples
        .iter()
        .enumerate()
        .filter(|(i, _)| i % 10 != 0)
        .map(|(_, s)| s.clone())
        .collect();
    println!("samples: train={} holdout={}", train.len(), holdout.len());

    let mut network = match arg(&args, "--init", "").as_str() {
        "" => Network::new(seed),
        init_path => Network::load(init_path).expect("初期重みを読み込めません"),
    };
    println!(
        "initial loss: train={:.4} holdout={:.4}",
        network.mean_loss(&train),
        network.mean_loss(&holdout)
    );
    let mut best_holdout = f64::INFINITY;
    let mut best_state: Option<Network> = None;
    let mut best_epoch = 0;
    for epoch in 0..epochs {
        let lr = lr0 * 0.85f64.powi(epoch as i32);
        shuffle(&mut train, &mut rng);
        network.train_epoch(&train, lr);
        let holdout_loss = network.mean_loss(&holdout);
        println!(
            "epoch {}/{} (lr={:.3}): train={:.4} holdout={:.4}",
            epoch + 1,
            epochs,
            lr,
            network.mean_loss(&train),
            holdout_loss
        );
        if holdout_loss < best_holdout {
            best_holdout = holdout_loss;
            best_state = Some(network.clone());
            best_epoch = epoch + 1;
        }
    }
    if let Some(best) = best_state {
        network = best;
    }
    println!("best holdout {best_holdout:.4} at epoch {best_epoch}");
    network.save(&out_path).unwrap();
    println!("saved weights -> {out_path}");
}
