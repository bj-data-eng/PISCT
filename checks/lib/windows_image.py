"""Inspect native AMD64 PE imports without executing the image or locating DLLs.

Format authority: https://learn.microsoft.com/en-us/windows/win32/debug/pe-format
Only loader-declared normal and delay imports are inspected. Calls to LoadLibrary
and graphics drivers selected by Windows at runtime are outside these tables.
"""

from pathlib import Path
import os
import re
import struct


class WindowsImageError(ValueError):
    """A Windows executable is malformed or requires non-system libraries."""


# Windows 10+ desktop components used by the native application. Do not expand
# this from files found on a developer machine: it may have optional runtimes.
_SYSTEM_LIBRARIES = frozenset(name + ".dll" for name in (
    "kernel32", "psapi", "pdh", "advapi32", "shell32", "ntdll", "powrprof",
    "ole32", "oleaut32", "user32", "gdi32", "uiautomationcore", "setupapi",
    "dxgi", "opengl32", "bcryptprimitives", "shlwapi", "imm32", "uxtheme",
    "dwmapi", "bcrypt", "userenv",
))
_API_SET = re.compile(r"(?:api|ext)-ms-win-[a-z0-9]+(?:-[a-z0-9]+)*\.dll")
_MAX_IMAGE_BYTES = 512 * 1024 * 1024
_MAX_IMPORTS = 4096


class _Image:
    def __init__(self, stream):
        self.stream = stream
        self.length = os.fstat(stream.fileno()).st_size
        if not 64 <= self.length <= _MAX_IMAGE_BYTES:
            raise WindowsImageError("PE image size is outside the supported bounds")
        if self.read(0, 2) != b"MZ":
            raise WindowsImageError("Windows executable has no DOS signature")
        pe = self.unpack("<I", 0x3c)[0]
        if pe < 64 or self.read(pe, 4) != b"PE\0\0":
            raise WindowsImageError("Windows executable has no PE signature")
        machine, count, _, _, _, optional_size, characteristics = self.unpack("<HHIIIHH", pe + 4)
        if machine != 0x8664 or not 1 <= count <= 96:
            raise WindowsImageError("Windows executable must be an AMD64 image with bounded sections")
        if not characteristics & 0x2 or characteristics & 0x2000:
            raise WindowsImageError("Windows image must be an executable, not a DLL")
        optional = pe + 24
        if optional_size < 112:
            raise WindowsImageError("truncated PE32+ optional header")
        header = self.read(optional, optional_size)
        if struct.unpack_from("<H", header)[0] != 0x20b:
            raise WindowsImageError("Windows executable must use PE32+")
        self.base = struct.unpack_from("<Q", header, 24)[0]
        self.image_size, self.headers_size = struct.unpack_from("<II", header, 56)
        directories = struct.unpack_from("<I", header, 108)[0]
        if directories > 16 or 112 + directories * 8 > optional_size:
            raise WindowsImageError("invalid PE data directory bounds")
        self.directories = [struct.unpack_from("<II", header, 112 + index * 8)
                            for index in range(directories)]
        sections = optional + optional_size
        if not sections + count * 40 <= self.headers_size <= self.length:
            raise WindowsImageError("invalid PE header or section table bounds")
        if not self.headers_size <= self.image_size:
            raise WindowsImageError("PE headers exceed image size")
        self.sections = []
        raw_ranges = []
        virtual_ranges = [(0, self.headers_size)]
        for index in range(count):
            size, rva, raw_size, raw = self.unpack("<IIII", sections + index * 40 + 8)
            extent = max(size, raw_size)
            if extent:
                if rva < self.headers_size or rva + extent > self.image_size:
                    raise WindowsImageError("PE section exceeds virtual image bounds")
                virtual_ranges.append((rva, rva + extent))
            if raw_size:
                if raw < self.headers_size or raw + raw_size > self.length:
                    raise WindowsImageError("truncated or invalid PE section data")
                raw_ranges.append((raw, raw + raw_size))
            self.sections.append((rva, extent, raw, raw_size))
        for ranges in (virtual_ranges, raw_ranges):
            ordered = sorted(ranges)
            if any(left[1] > right[0] for left, right in zip(ordered, ordered[1:])):
                raise WindowsImageError("overlapping PE sections")

    def read(self, offset, size):
        if offset < 0 or size < 0 or offset + size > self.length:
            raise WindowsImageError("truncated PE image")
        self.stream.seek(offset)
        result = self.stream.read(size)
        if len(result) != size:
            raise WindowsImageError("truncated PE image")
        return result

    def unpack(self, format, offset):
        return struct.unpack(format, self.read(offset, struct.calcsize(format)))

    def location(self, rva, size):
        if rva < 0 or size < 1 or rva + size > self.image_size:
            raise WindowsImageError("PE import RVA exceeds image bounds")
        if rva < self.headers_size:
            offset, available = rva, self.headers_size - rva
        else:
            matches = [(raw + rva - start, raw_size - (rva - start))
                       for start, extent, raw, raw_size in self.sections
                       if start <= rva < start + extent]
            if len(matches) != 1:
                raise WindowsImageError("PE import RVA has no unique section")
            offset, available = matches[0]
        if size > available or offset + size > self.length:
            raise WindowsImageError("PE import RVA has no complete file-backed data")
        return offset, available

    def name(self, rva):
        if not rva:
            raise WindowsImageError("PE import has no library name")
        offset, available = self.location(rva, 1)
        raw = self.read(offset, min(available, 256))
        end = raw.find(b"\0")
        if end <= 0:
            raise WindowsImageError("PE library name is empty, unterminated, or too long")
        try:
            name = raw[:end].decode("ascii").lower()
        except UnicodeError:
            raise WindowsImageError("PE library name is not ASCII") from None
        if not all(32 < ord(character) < 127 for character in name):
            raise WindowsImageError("PE library name contains invalid characters")
        return name

    def imports(self, index, *, delayed=False):
        if index >= len(self.directories):
            return []
        rva, size = self.directories[index]
        if rva == size == 0:
            return []
        stride = 32 if delayed else 20
        if not rva or size < stride or size > (_MAX_IMPORTS + 1) * stride:
            raise WindowsImageError("invalid PE import directory size")
        offset, _ = self.location(rva, size)
        names = []
        for position in range(size // stride):
            fields = self.unpack("<8I" if delayed else "<5I", offset + position * stride)
            if not any(fields):
                return names
            name = fields[1] if delayed else fields[3]
            if delayed:
                if fields[0] not in (0, 1):
                    raise WindowsImageError("unsupported PE delay import attributes")
                if fields[0] == 0:
                    name -= self.base
            names.append(self.name(name))
            if len(names) > _MAX_IMPORTS:
                raise WindowsImageError("too many PE library imports")
        raise WindowsImageError("PE import directory has no terminating descriptor")


def imported_libraries(path: Path) -> tuple[str, ...]:
    """Return sorted, lowercase normal and delay imports of an AMD64 executable.

    Reads only bounded headers, descriptors, and ASCII names, never image code.
    Malformed, truncated, ambiguous, or unsupported images raise WindowsImageError;
    ordinary file-access failures propagate as OSError.
    """
    with Path(path).open("rb") as stream:
        image = _Image(stream)
        return tuple(sorted(set(image.imports(1) + image.imports(13, delayed=True))))


def require_standalone(path: Path) -> None:
    """Reject imports requiring a runtime installer or additional private DLLs."""
    libraries = imported_libraries(path)
    forbidden = [name for name in libraries
                 if name not in _SYSTEM_LIBRARIES and not _API_SET.fullmatch(name)]
    if forbidden:
        detail = ", ".join(forbidden[:16])
        if len(forbidden) > 16:
            detail += f" (+{len(forbidden) - 16} more)"
        raise WindowsImageError(
            "Windows executable requires non-system DLLs: " + detail)
