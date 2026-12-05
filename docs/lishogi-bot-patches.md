# Lishogi-Bot ブリッジへのローカルパッチ記録

ボット oki2a24bot1 のブリッジ（TheYoBots/Lishogi-Bot、Mac 上の
`~/Lishogi-Bot`）には、上流にないローカル修正が2件入っている。
Mac の故障・再構築に備え、差分をここに記録する（2026-12-05 に
`git diff -- '*.py'` で取得。貼り付け時に化けた引用符は通常の
`"` に戻してある）。

再適用は、ブリッジのリポジトリ直下で下記差分を
`git apply` するか、手で同じ変更を入れる。対象ファイルは
`model.py` と `engine_ctrl/usi.py` の2つだけである
（`config.yml` はトークンを含むため、ここには記録しない）。

## パッチ1: model.py — 挑戦情報の欠損キーへの耐性

Lishogi の挑戦イベントには `speed` キーが含まれない場合があり、
そのままでは KeyError で落ちる。欠損キーは既定値で補い、
`speed` は持ち時間設定（timeControl）から推定する
（推定総時間 = limit + 40 × increment/byoyomi、区分は
lichess 式の境界）。

```diff
diff --git a/model.py b/model.py
index 0ca1a0b..843b13a 100644
--- a/model.py
+++ b/model.py
@@ -5,10 +5,26 @@ from urllib.parse import urljoin
 class Challenge:
     def __init__(self, c_info):
         self.id = c_info["id"]
-        self.rated = c_info["rated"]
-        self.variant = c_info["variant"]["key"]
-        self.perf_name = c_info["perf"]["name"]
-        self.speed = c_info["speed"]
+        self.rated = c_info.get("rated", False)
+        self.variant = c_info.get("variant", {}).get("key", "")
+        self.perf_name = c_info.get("perf", {}).get("name", "")
+        self.speed = c_info.get("speed")
+        if not self.speed:
+            tc = c_info.get("timeControl", {})
+            if tc.get("type") in ("correspondence", "unlimited") or "limit" not in tc:
+                self.speed = "correspondence"
+            else:
+                est = tc.get("limit", 0) + 40 * (tc.get("increment") or tc.get("byoyomi") or 0)
+                if est < 30:
+                    self.speed = "ultraBullet"
+                elif est < 180:
+                    self.speed = "bullet"
+                elif est < 480:
+                    self.speed = "blitz"
+                elif est < 1500:
+                    self.speed = "rapid"
+                else:
+                    self.speed = "classical"
         self.increment = c_info.get("timeControl", {}).get("increment", -1)
         self.byoyomi = c_info.get("timeControl", {}).get("byoyomi", -1)
         self.base = c_info.get("timeControl", {}).get("limit", -1)
```

## パッチ2: engine_ctrl/usi.py — エンジン終了処理のフォールバック

対局後のエンジン終了で `os.killpg` が失敗する
（ProcessLookupError / PermissionError）とブリッジが落ちる。
失敗時はプロセス単体の kill に落とし、それも失敗したら
無視する。

```diff
diff --git a/engine_ctrl/usi.py b/engine_ctrl/usi.py
index 6c25ac1..14df534 100644
--- a/engine_ctrl/usi.py
+++ b/engine_ctrl/usi.py
@@ -50,7 +50,13 @@ class Engine:
             self.proccess.send_signal(signal.CTRL_BREAK_EVENT)
         except AttributeError:
             # Unix
-            os.killpg(self.proccess.pid, signal.SIGKILL)
+            try:
+                os.killpg(self.proccess.pid, signal.SIGKILL)
+            except (ProcessLookupError, PermissionError):
+                try:
+                    self.proccess.kill()
+                except Exception:
+                    pass

     def send(self, line):
         logger.debug(f"<< {line}")
```
