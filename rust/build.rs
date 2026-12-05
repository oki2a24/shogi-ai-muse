//! ビルド識別子（git の短いハッシュ）を埋め込む。
//!
//! どのビルドが動いているかを USI の id name で判別できるように
//! する。git が使えない環境（アーカイブからのビルド等）では
//! "unknown" になる。未コミットの変更がある場合は "-dirty" を
//! 付ける。

use std::process::Command;

fn git_output(args: &[&str]) -> Option<String> {
    let output = Command::new("git").args(args).output().ok()?;
    if !output.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

fn main() {
    let hash = git_output(&["rev-parse", "--short", "HEAD"])
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "unknown".to_string());
    let dirty = git_output(&["status", "--porcelain"]).is_some_and(|s| !s.is_empty());
    let id = if dirty { format!("{hash}-dirty") } else { hash };
    println!("cargo:rustc-env=SHOGI_BUILD_ID={id}");
}
