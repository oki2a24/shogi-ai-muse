"""パッケージの土台が読み込めることを確認するスモークテスト。"""

import unittest

import shogi_ai


class TestSmoke(unittest.TestCase):
    """土台の健全性を確認するテスト。"""

    def test_package_importable(self):
        # why: 以後のすべての実装は、このパッケージが読み込めることが前提になるため
        self.assertIsNotNone(shogi_ai)


if __name__ == "__main__":
    unittest.main()
