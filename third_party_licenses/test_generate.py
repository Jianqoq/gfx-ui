"""Exercise the distribution inventory against the locked Cargo sources."""

import json
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

from third_party_licenses import generate


class NativeNotices(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        metadata = json.loads(generate.cargo("metadata", "--all-features", "--format-version", "1"))
        cls.packages = generate.native_packages(metadata)
        cls.text = generate.notices(cls.packages)

    def test_embedded_notices_survive_package_license_selection(self):
        for credit in (
            "This software is based in part on the work of the Independent JPEG Group.",
            "Copyright (c) 2014 The Piston Developers",
            "Copyright (c) 1994 Anthony Dekker",
            "that this copyright notice remain intact.",
            "Copyright 2006 The Android Open Source Project",
            "Copyright 2008 The Android Open Source Project",
            "Copyright 2014 Google Inc.",
            "https://www.w3.org/TR/css-ui-3/#cursor",
            "BEGINNING OF W3C LICENSE",
            "END OF W3C SHORT NOTICE",
            "Copyright (c) 2011-2020 Microsoft Corp",
            "Copyright (c) 2018 Nicholas Frechette",
            "Copyright (c) 2005 - G-Truc Creation",
        ):
            with self.subTest(credit=credit):
                self.assertEqual(self.text.count(credit), 1)

    def test_complete_upstream_texts_are_kept_alongside_package_licenses(self):
        for key, path in (
            ("yoke 0.8.4", "LICENSE"),
            ("glam 0.34.4", "ATTRIBUTION.md"),
            ("color_quant 1.1.0", "LICENSE"),
            ("tiny-skia-path 0.12.0", "LICENSE"),
        ):
            with self.subTest(key=key):
                folder = Path(self.packages[key]["manifest_path"]).parent
                self.assertEqual(self.text.count(generate.read(folder / path)), 1)

    def test_unreviewed_upgrade_cannot_silently_drop_source_notices(self):
        package = dict(self.packages["image 0.25.10"], version="99.0.0")
        with self.assertRaisesRegex(ValueError, "image 99.0.0"):
            generate.notices({"image 99.0.0": package})

    def test_truncated_source_notices_stop_generation(self):
        with TemporaryDirectory() as directory:
            source = Path(directory) / "lib.rs"
            source.write_text("/* incomplete notice", encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "leading notice"):
                generate.leading_notice(source)
            source.write_text(
                "// This file contains a portion of the CSS Basic User Interface\n"
                "// --------- BEGINNING OF W3C LICENSE\n",
                encoding="utf-8",
            )
            with self.assertRaisesRegex(ValueError, "W3C notice"):
                generate.cursor_notice(source)
            with self.assertRaisesRegex(ValueError, "source copyrights"):
                generate.source_copyrights(source.parent)
