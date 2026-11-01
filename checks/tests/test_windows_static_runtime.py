"""Exercise the Windows Cargo configuration with a native executable and macro."""
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "checks"))


@unittest.skipUnless(os.name == "nt", "native Windows runtime linking")
class StaticRuntime(unittest.TestCase):
    def test_default_and_explicit_target_builds_need_no_redistributable(self):
        from lib.windows_image import imported_libraries, require_standalone

        with tempfile.TemporaryDirectory(prefix="pisct-static-build-") as directory:
            root = Path(directory)
            (root / "src").mkdir()
            (root / "macro/src").mkdir(parents=True)
            (root / "Cargo.toml").write_text(
                '[package]\nname="pisct-static-consumer"\nversion="0.1.0"\n'
                'edition="2024"\n[dependencies]\npisct-static-macro={path="macro"}\n',
                encoding="utf-8", newline="\n")
            (root / "src/main.rs").write_text(
                '#![forbid(unsafe_code)]\n'
                'fn main() { println!("{}", pisct_static_macro::answer!()); }\n',
                encoding="utf-8", newline="\n")
            (root / "macro/Cargo.toml").write_text(
                '[package]\nname="pisct-static-macro"\nversion="0.1.0"\n'
                'edition="2024"\n[lib]\nproc-macro=true\n',
                encoding="utf-8", newline="\n")
            (root / "macro/src/lib.rs").write_text(
                '#![forbid(unsafe_code)]\nextern crate proc_macro;\n'
                '#[proc_macro]\npub fn answer(_: proc_macro::TokenStream) '
                '-> proc_macro::TokenStream { "42".parse().unwrap() }\n',
                encoding="utf-8", newline="\n")
            configuration = ROOT / ".cargo/config.toml"
            if configuration.is_file():
                (root / ".cargo").mkdir()
                shutil.copyfile(configuration, root / ".cargo/config.toml")
            environment = os.environ.copy()
            for name in ("RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS", "CARGO_TARGET_DIR",
                         "CARGO_BUILD_RUSTFLAGS", "CARGO_BUILD_TARGET",
                         "CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS"):
                environment.pop(name, None)
            environment.update(CARGO_BUILD_JOBS="1", CARGO_PROFILE_DEV_DEBUG="0")

            def invoke(arguments):
                result = subprocess.run(arguments, cwd=root, env=environment,
                                        stdin=subprocess.DEVNULL, capture_output=True,
                                        text=True, timeout=120)
                self.assertEqual(result.returncode, 0, result.stderr)
                return result

            invoke(["cargo", "generate-lockfile", "--offline"])
            for target in (None, "x86_64-pc-windows-msvc"):
                with self.subTest(target=target or "default"):
                    arguments = ["cargo", "build", "--offline", "--locked"]
                    if target:
                        arguments.extend(["--target", target])
                    invoke(arguments)
                    output = root / "target"
                    if target:
                        output /= target
                    executable = output / "debug/pisct-static-consumer.exe"
                    self.assertEqual(invoke([str(executable)]).stdout, "42\n")
                    self.assertNotIn("vcruntime140.dll", imported_libraries(executable))
                    require_standalone(executable)


if __name__ == "__main__":
    unittest.main()
