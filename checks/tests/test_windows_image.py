"""PE import policy and malformed-image tests, independent of host DLL lookup."""

from pathlib import Path
import struct
import sys
import tempfile
import unittest
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from lib.windows_image import WindowsImageError, imported_libraries, require_standalone
from release_lib import package
from release_lib.common import ReleaseError


PE = 0x80
OPTIONAL = PE + 24
SECTIONS = OPTIONAL + 240
DIRECTORIES = OPTIONAL + 112
IMPORTS = 0x600
DELAY = 0x800


def executable(normal=(), delayed=(), *, legacy_delay=False):
    """Construct PE32+ per Microsoft's PE specification, without parser helpers.

    Two file-backed sections contain a return-zero x64 entry point, terminated
    import descriptors, empty lookup/address tables, and ASCII library names.
    RVAs deliberately differ from raw offsets to reveal incorrect RVA mapping.
    """
    data = bytearray(0x1600)
    data[:2] = b"MZ"
    struct.pack_into("<I", data, 0x3c, PE)
    data[PE:PE + 4] = b"PE\0\0"
    struct.pack_into("<HHIIIHH", data, PE + 4, 0x8664, 2, 0, 0, 0, 240, 0x22)
    struct.pack_into("<H", data, OPTIONAL, 0x20b)
    struct.pack_into("<III", data, OPTIONAL + 4, 0x200, 0x1000, 0)
    struct.pack_into("<II", data, OPTIONAL + 16, 0x1000, 0x1000)
    base = 0x400000 if legacy_delay else 0x140000000
    struct.pack_into("<QII", data, OPTIONAL + 24, base, 0x1000, 0x200)
    struct.pack_into("<HH", data, OPTIONAL + 40, 6, 0)
    struct.pack_into("<HH", data, OPTIONAL + 48, 6, 0)
    struct.pack_into("<II", data, OPTIONAL + 56, 0x3000, 0x400)
    struct.pack_into("<HH", data, OPTIONAL + 68, 3, 0x8160)
    struct.pack_into("<QQQQ", data, OPTIONAL + 72, 0x100000, 0x1000, 0x100000, 0x1000)
    struct.pack_into("<I", data, OPTIONAL + 108, 16)
    for offset, name, size, rva, raw_size, raw, flags in (
        (SECTIONS, b".text", 3, 0x1000, 0x200, 0x400, 0x60000020),
        (SECTIONS + 40, b".rdata", 0x1000, 0x2000, 0x1000, 0x600, 0x40000040),
    ):
        struct.pack_into("<8sIIIIIIHHI", data, offset,
                         name, size, rva, raw_size, raw, 0, 0, 0, 0, flags)
    data[0x400:0x403] = b"\x31\xc0\xc3"
    names = 0xa00
    for libraries, delayed_import in ((normal, False), (delayed, True)):
        if not libraries:
            continue
        table, rva, stride, index = (DELAY, 0x2200, 32, 13) if delayed_import else (IMPORTS, 0x2000, 20, 1)
        struct.pack_into("<II", data, DIRECTORIES + index * 8, rva, (len(libraries) + 1) * stride)
        for position, library in enumerate(libraries):
            encoded = library.encode("ascii") + b"\0"
            data[names:names + len(encoded)] = encoded
            name_rva = names - 0x600 + 0x2000
            if delayed_import:
                bias = base if legacy_delay else 0
                struct.pack_into("<8I", data, table + position * stride,
                                 0 if legacy_delay else 1, name_rva + bias,
                                 0x2840 + bias, 0x2820 + bias, 0x2800 + bias, 0, 0, 0)
            else:
                struct.pack_into("<5I", data, table + position * stride,
                                 0x2800, 0, 0, name_rva, 0x2820)
            names += len(encoded)
    return data


class WindowsImage(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory(prefix="pisct-pe-imports-")
        self.addCleanup(temporary.cleanup)
        self.path = Path(temporary.name) / "native.exe"

    def inspect(self, data):
        self.path.write_bytes(data)
        return imported_libraries(self.path)

    def reject(self, data):
        with self.assertRaises(WindowsImageError):
            self.inspect(data)

    def test_reads_normal_and_delay_imports_with_distinct_rvas_and_offsets(self):
        self.assertEqual(self.inspect(executable(
            ["Kernel32.DLL", "USER32.dll"], ["dxgi.dll", "KERNEL32.dll"],
        )), ("dxgi.dll", "kernel32.dll", "user32.dll"))

    def test_reads_legacy_delay_virtual_addresses_using_image_base(self):
        self.assertEqual(self.inspect(executable(delayed=["user32.dll"], legacy_delay=True)),
                         ("user32.dll",))

    def test_empty_import_tables_are_valid(self):
        self.assertEqual(self.inspect(executable()), ())
        require_standalone(self.path)

    def test_os_components_and_api_sets_need_no_redistributable(self):
        libraries = [
            "kernel32.dll", "psapi.dll", "pdh.dll", "advapi32.dll", "shell32.dll",
            "ntdll.dll", "powrprof.dll", "ole32.dll", "oleaut32.dll", "user32.dll",
            "gdi32.dll", "uiautomationcore.dll", "setupapi.dll", "dxgi.dll", "opengl32.dll",
            "bcryptprimitives.dll", "shlwapi.dll", "imm32.dll", "uxtheme.dll", "dwmapi.dll",
            "bcrypt.dll", "userenv.dll", "api-ms-win-core-synch-l1-2-0.dll",
            "EXT-MS-WIN-NTUSER-WINDOW-L1-1-0.DLL",
        ]
        # Keep the descriptors separate from the subsequent delay table.
        self.inspect(executable(libraries[:12], libraries[12:]))
        require_standalone(self.path)

    def test_vc_runtime_and_private_imports_are_rejected_in_both_tables(self):
        for name in ("VCRUNTIME140.dll", "vcruntime140_1.dll", "MSVCP140.dll", "CONCRT140.dll",
                     "private-helper.dll", "python313.dll", "msvcp_win_private.dll"):
            for delayed in (False, True):
                with self.subTest(name=name, delayed=delayed):
                    self.inspect(executable(**{"delayed" if delayed else "normal": [name]}))
                    with self.assertRaisesRegex(WindowsImageError, "non-system DLLs"):
                        require_standalone(self.path)

    def test_dll_paths_and_api_set_lookalikes_cannot_bypass_policy(self):
        for name in ("../kernel32.dll", r"C:\Windows\kernel32.dll", "kernel32.dll.",
                     "api-ms-win-private.dll.evil", "ext-ms-win-../private.dll"):
            with self.subTest(name=name):
                self.inspect(executable(normal=[name]))
                with self.assertRaises(WindowsImageError):
                    require_standalone(self.path)

    def test_import_name_can_be_in_mapped_headers(self):
        data = executable(normal=["unused.dll"])
        data[0x300:0x30d] = b"kernel32.dll\0"
        struct.pack_into("<I", data, IMPORTS + 12, 0x300)
        self.assertEqual(self.inspect(data), ("kernel32.dll",))

    def test_truncated_headers_and_raw_sections_are_rejected(self):
        data = executable(normal=["kernel32.dll"])
        for end in (0, 1, 63, PE + 3, OPTIONAL + 100, SECTIONS + 79, len(data) - 1):
            with self.subTest(end=end):
                self.reject(data[:end])

    def test_non_pe_wrong_architecture_pe32_and_dll_images_are_rejected(self):
        for offset, format, value in ((0, "<H", 0), (0x3c, "<I", 0xfffffff0),
                                     (PE, "<I", 0), (PE + 4, "<H", 0xaa64),
                                     (OPTIONAL, "<H", 0x10b), (PE + 22, "<H", 0x2022)):
            with self.subTest(offset=offset, value=value):
                data = executable()
                struct.pack_into(format, data, offset, value)
                self.reject(data)

    def test_optional_header_section_count_and_directory_bounds_are_checked(self):
        for offset, format, value in ((PE + 6, "<H", 0), (PE + 6, "<H", 97),
                                     (PE + 20, "<H", 111), (PE + 20, "<H", 112),
                                     (OPTIONAL + 108, "<I", 17),
                                     (OPTIONAL + 60, "<I", SECTIONS),
                                     (OPTIONAL + 56, "<I", 0x300)):
            with self.subTest(offset=offset, value=value):
                data = executable()
                struct.pack_into(format, data, offset, value)
                self.reject(data)

    def test_overlapping_header_raw_and_virtual_sections_are_rejected(self):
        for offset, value in ((SECTIONS + 40 + 12, 0x1000), (SECTIONS + 40 + 20, 0x400),
                              (SECTIONS + 40 + 20, 0x200), (SECTIONS + 40 + 12, 0x100),
                              (SECTIONS + 40 + 12, 0x3000)):
            with self.subTest(offset=offset, value=value):
                data = executable()
                struct.pack_into("<I", data, offset, value)
                self.reject(data)

    def test_directory_rvas_cannot_reference_unmapped_or_incomplete_data(self):
        for rva, size in ((0, 40), (0x2000, 0), (0x800, 40), (0x2ff0, 40),
                          (0xfffffff0, 40), (0x2000, 19), (0x2000, 20 * 4098)):
            with self.subTest(rva=rva, size=size):
                data = executable(normal=["kernel32.dll"])
                struct.pack_into("<II", data, DIRECTORIES + 8, rva, size)
                self.reject(data)

    def test_names_cannot_reference_unmapped_virtual_only_or_out_of_image_data(self):
        for rva in (0, 0x800, 0x3000, 0xffffffff, 0x3200):
            with self.subTest(rva=rva):
                data = executable(normal=["kernel32.dll"])
                # .rdata has a file-backed 0x1000-byte prefix and a virtual tail.
                struct.pack_into("<I", data, SECTIONS + 40 + 8, 0x1800)
                struct.pack_into("<I", data, OPTIONAL + 56, 0x4000)
                struct.pack_into("<I", data, IMPORTS + 12, rva)
                self.reject(data)

    def test_empty_non_ascii_control_and_unterminated_names_are_rejected(self):
        for raw in (b"\0", b"\xff\0", b"kernel32\n.dll\0", b"a" * 256):
            with self.subTest(raw=raw[:20]):
                data = executable(normal=["unused.dll"])
                data[0xa00:0xa00 + len(raw)] = raw
                self.reject(data)
        data = executable(normal=["unused.dll"])
        struct.pack_into("<I", data, IMPORTS + 12, 0x2ff0)
        data[-16:] = b"a" * 16
        self.reject(data)

    def test_both_descriptor_arrays_require_terminators_inside_declared_size(self):
        for index, stride in ((1, 20), (13, 32)):
            with self.subTest(index=index):
                data = executable(normal=["kernel32.dll"], delayed=["user32.dll"])
                struct.pack_into("<I", data, DIRECTORIES + index * 8 + 4, stride)
                self.reject(data)

    def test_delay_attributes_and_legacy_pointer_underflow_are_rejected(self):
        for attributes in (0, 2, 0xffffffff):
            with self.subTest(attributes=attributes):
                data = executable(delayed=["kernel32.dll"])
                struct.pack_into("<I", data, DELAY, attributes)
                self.reject(data)


class NativeBuildImports(unittest.TestCase):
    def build(self, image, target="x86_64-pc-windows-msvc"):
        with tempfile.TemporaryDirectory(prefix="pisct-built-imports-") as temporary:
            root = Path(temporary)
            output = root / "cargo-target"
            binary = "pisct.exe" if target == "x86_64-pc-windows-msvc" else "pisct"

            def compile(arguments, **kwargs):
                self.assertEqual(arguments[:2], ["cargo", "build"])
                actual = output / target / "native-release" / binary
                actual.parent.mkdir(parents=True)
                actual.write_bytes(image)

            with mock.patch.object(package, "TARGET", target), mock.patch.object(package, "BINARY", binary), \
                    mock.patch.object(package, "command", side_effect=compile):
                package.build_cli(root, output, {})

    def test_successful_cargo_build_rejects_non_system_normal_and_delay_imports(self):
        for image in (executable(normal=["VCRUNTIME140.dll"]),
                      executable(delayed=["private.dll"])):
            with self.subTest(delayed=b"private.dll" in image):
                with self.assertRaisesRegex(ReleaseError, "non-system DLLs"):
                    self.build(image)

    def test_successful_cargo_build_rejects_non_pe_artifact(self):
        with self.assertRaisesRegex(ReleaseError, "Windows executable"):
            self.build(b"not a native executable")

    def test_successful_standalone_windows_artifact_is_accepted(self):
        self.build(executable(normal=["kernel32.dll"], delayed=["user32.dll"]))

    def test_macos_build_keeps_its_existing_artifact_contract(self):
        self.build(b"\xcf\xfa\xed\xfe Mach-O fixture", target="aarch64-apple-darwin")


if __name__ == "__main__":
    unittest.main()
