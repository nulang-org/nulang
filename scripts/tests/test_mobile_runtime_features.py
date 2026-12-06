import sys
import unittest
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from check_mobile_runtime_features import check_features, NATIVE_DEPENDENCIES

class MobileRuntimeFeaturesTests(unittest.TestCase):
    def setUp(self):
        self.features = {
            "default": ["full"], "full": ["native-codegen"],
            "native-codegen": sorted(NATIVE_DEPENDENCIES),
            "mobile-runtime": [], "ffi": ["dep:libloading"],
        }

    def test_transitive_default_passes(self):
        check_features(self.features)

    def test_direct_default_passes(self):
        self.features["default"] = ["native-codegen"]
        check_features(self.features)

    def test_mobile_transitive_codegen_rejected(self):
        self.features["mobile-runtime"] = ["helper"]
        self.features["helper"] = ["native-codegen"]
        with self.assertRaises(ValueError):
            check_features(self.features)

    def test_mobile_transitive_dynamic_loader_rejected(self):
        self.features["mobile-runtime"] = ["helper"]
        self.features["helper"] = ["ffi"]
        with self.assertRaises(ValueError):
            check_features(self.features)

    def test_mobile_direct_ffi_rejected(self):
        self.features["mobile-runtime"] = ["ffi"]
        with self.assertRaises(ValueError):
            check_features(self.features)

    def test_mobile_indirect_wasmtime_rejected(self):
        self.features["mobile-runtime"] = ["helper"]
        self.features["helper"] = ["dep:wasmtime"]
        with self.assertRaises(ValueError):
            check_features(self.features)

    def test_missing_native_ownership_rejected(self):
        self.features["native-codegen"].remove("dep:cranelift")
        with self.assertRaises(ValueError):
            check_features(self.features)

    def test_default_without_codegen_rejected(self):
        self.features["full"] = []
        with self.assertRaises(ValueError):
            check_features(self.features)

    def test_cycle_does_not_hide_codegen(self):
        self.features["full"] = ["default", "native-codegen"]
        check_features(self.features)
        self.features["mobile-runtime"] = ["helper"]
        self.features["helper"] = ["mobile-runtime", "native-codegen"]
        with self.assertRaises(ValueError):
            check_features(self.features)

    def test_missing_mobile_profile_rejected(self):
        del self.features["mobile-runtime"]
        with self.assertRaises(ValueError):
            check_features(self.features)
