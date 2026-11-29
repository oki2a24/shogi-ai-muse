//! 評価関数の重みを Texel 法で最適化する開発用ツール。
//!
//! 教師データ（SFEN・先手視点の探索評価値・対局結果）の JSONL を読み、
//! sigmoid(評価/400) が目標確率（探索評価値と対局結果の混合）に
//! 近づくよう、線形評価の重みを Adam で調整する。初期値は現在の
//! DEFAULT_WEIGHTS で、初期値からの乖離には小さな罰則を付ける。

use shogi_ai_rs::board::Board;
use shogi_ai_rs::evaluate::{extract_features, DEFAULT_WEIGHTS, N_WEIGHTS};
use shogi_ai_rs::nnue::Rng;
use std::io::Write;

/// コマンドライン引数から key の次の値を取得する。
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

/// JSON行から "key": 数値 を取り出す（train.rs と同じ簡易抽出）。
fn extract_number(line: &str, key: &str) -> Option<f64> {
    let pattern = format!("\"{key}\":");
    let start = line.find(&pattern)? + pattern.len();
    let rest = line[start..].trim_start();
    let end = rest
        .find(|c: char| !(c.is_ascii_digit() || c == '-' || c == '.' || c == 'e' || c == 'E' || c == '+'))
        .unwrap_or(rest.len());
    rest[..end].trim().parse().ok()
}

/// JSON行から "sfen": "..." を取り出す。
fn extract_sfen(line: &str) -> Option<String> {
    let key = "\"sfen\": \"";
    let start = line.find(key)? + key.len();
    let end = line[start..].find('"')? + start;
    Some(line[start..end].to_string())
}

/// ロジスティック関数。
fn sigmoid(x: f64) -> f64 {
    1.0 / (1.0 + (-x).exp())
}

/// 目標確率。mode が "result" のときは対局結果そのもの、
/// それ以外は探索評価値の勝率換算と対局結果を半々に混ぜる
/// （train.rs の target_score と同じ方針を確率空間で表したもの）。
fn target_probability(score: f64, result: f64, mode: &str) -> f64 {
    if mode == "result" {
        result
    } else {
        0.5 * sigmoid(score / 400.0) + 0.5 * result
    }
}

/// サンプル全体に対する平均二乗誤差を返す。
fn mean_loss(samples: &[([f64; N_WEIGHTS], f64)], w: &[f64; N_WEIGHTS]) -> f64 {
    let mut total = 0.0;
    for (f, t) in samples {
        let eval: f64 = f.iter().zip(w.iter()).map(|(a, b)| a * b).sum();
        let p = sigmoid(eval / 400.0);
        total += (p - t) * (p - t);
    }
    total / samples.len() as f64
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

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let data_arg = arg(&args, "--data", "../tools/data/r7_base.jsonl");
    let epochs: usize = arg(&args, "--epochs", "300").parse().unwrap();
    let lr: f64 = arg(&args, "--lr", "0.5").parse().unwrap();
    let anchor: f64 = arg(&args, "--anchor", "3e-6").parse().unwrap();
    let seed: u64 = arg(&args, "--seed", "7").parse().unwrap();
    let out_path = arg(&args, "--out", "../tools/data/tuned_weights.txt");
    let target_mode = arg(&args, "--target", "blend");

    let mut samples: Vec<([f64; N_WEIGHTS], f64)> = Vec::new();
    for path in data_arg.split(',') {
        let text = std::fs::read_to_string(path).unwrap();
        for line in text.lines() {
            let (Some(sfen), Some(score), Some(result)) = (
                extract_sfen(line),
                extract_number(line, "score"),
                extract_number(line, "result"),
            ) else {
                continue;
            };
            let board = Board::from_sfen(&sfen);
            let feats = extract_features(&board);
            let mut f = [0.0f64; N_WEIGHTS];
            for i in 0..N_WEIGHTS {
                f[i] = feats[i] as f64;
            }
            samples.push((f, target_probability(score, result, &target_mode)));
        }
    }
    let mut rng = Rng::new(seed);
    shuffle(&mut samples, &mut rng);
    let holdout: Vec<_> = samples.iter().step_by(10).cloned().collect();
    let train: Vec<_> = samples
        .iter()
        .enumerate()
        .filter(|(i, _)| i % 10 != 0)
        .map(|(_, s)| s.clone())
        .collect();
    println!(
        "samples: train {} holdout {}",
        train.len(),
        holdout.len()
    );

    let w0: [f64; N_WEIGHTS] = DEFAULT_WEIGHTS.map(|v| v as f64);
    let mut w = w0;
    println!(
        "initial loss: train {:.5} holdout {:.5}",
        mean_loss(&train, &w),
        mean_loss(&holdout, &w)
    );

    // Adam によるミニバッチ最適化
    let mut m = [0.0f64; N_WEIGHTS];
    let mut v = [0.0f64; N_WEIGHTS];
    let batch = 1024usize;
    let mut step = 0usize;
    let mut order: Vec<usize> = (0..train.len()).collect();
    for epoch in 0..epochs {
        shuffle(&mut order, &mut rng);
        for chunk in order.chunks(batch) {
            step += 1;
            let mut grad = [0.0f64; N_WEIGHTS];
            for &idx in chunk {
                let (f, t) = &train[idx];
                let eval: f64 = f.iter().zip(w.iter()).map(|(a, b)| a * b).sum();
                let p = sigmoid(eval / 400.0);
                // d(MSE)/d(eval) = 2(p-t) * p(1-p) / 400
                let d = 2.0 * (p - t) * p * (1.0 - p) / 400.0;
                for i in 0..N_WEIGHTS {
                    grad[i] += d * f[i];
                }
            }
            let n = chunk.len() as f64;
            for i in 0..N_WEIGHTS {
                grad[i] = grad[i] / n + 2.0 * anchor * (w[i] - w0[i]);
            }
            let b1 = 0.9f64;
            let b2 = 0.999f64;
            for i in 0..N_WEIGHTS {
                // 歩の価値（添字0）は評価の物差しとして100に固定する。
                // 全重みが一様に縮むと sigmoid の誤差だけが下がって
                // 見える退化を防ぐためである。
                if i == 0 {
                    continue;
                }
                m[i] = b1 * m[i] + (1.0 - b1) * grad[i];
                v[i] = b2 * v[i] + (1.0 - b2) * grad[i] * grad[i];
                let m_hat = m[i] / (1.0 - b1.powi(step as i32));
                let v_hat = v[i] / (1.0 - b2.powi(step as i32));
                w[i] -= lr * m_hat / (v_hat.sqrt() + 1e-8);
            }
        }
        if (epoch + 1) % 50 == 0 || epoch + 1 == epochs {
            println!(
                "epoch {}: train {:.5} holdout {:.5}",
                epoch + 1,
                mean_loss(&train, &w),
                mean_loss(&holdout, &w)
            );
        }
    }

    let rounded: [i32; N_WEIGHTS] = w.map(|x| x.round() as i32);
    println!("initial -> tuned weights:");
    for i in 0..N_WEIGHTS {
        println!("  [{i:2}] {:6} -> {:6}", DEFAULT_WEIGHTS[i], rounded[i]);
    }
    let mut out = std::fs::File::create(&out_path).unwrap();
    writeln!(out, "{rounded:?}").unwrap();
    println!("wrote {out_path}");
}
