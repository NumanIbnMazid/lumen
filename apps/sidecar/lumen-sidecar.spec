# PyInstaller spec for the Lumen sidecar (brief 0006).
#
# Produces `dist/lumen-sidecar/lumen-sidecar` (one-dir, not one-file: --onefile
# unpacks to /tmp on every launch — adds ~3s startup and breaks model caching).
#
# Build:
#   pyinstaller --noconfirm lumen-sidecar.spec
#
# The collected packages each hide modules from PyInstaller's static analyzer
# (CTranslate2 native libs, torch C++ extensions, lazy-loaded transformers
# tokenizers), so we use `collect_all` rather than enumerating hidden imports.

# ruff: noqa: F821, E501

from PyInstaller.utils.hooks import collect_all, collect_submodules


def _collect(pkg: str):
    datas, binaries, hiddenimports = collect_all(pkg)
    return datas, binaries, hiddenimports


_pkgs = [
    "faster_whisper",      # ASR model + CTranslate2 runtime
    "pyannote",            # diarization configs + pipeline yaml
    "pyannote.audio",      # speaker embedding model wrappers
    "torch",               # CPU torch + Metal backend on Apple Silicon
    "torchaudio",          # mel-spectrogram ops used by pyannote
    "scipy",               # resample_poly in api/transcribe.py
    "transformers",        # pyannote loads HF tokenizers/configs
    "huggingface_hub",     # model download path used internally
    "numpy",               # core array ops
    "speechbrain",         # pyannote/embedding backend
    "lightning_fabric",    # speechbrain/pyannote runtime dep
    "pytorch_lightning",   # ditto
]

datas: list = []
binaries: list = []
hiddenimports: list = []

for _pkg in _pkgs:
    d, b, h = _collect(_pkg)
    datas += d
    binaries += b
    hiddenimports += h

# uvicorn loads its protocol/loop/lifespan implementations via importlib at
# runtime, so PyInstaller can't see them statically.
hiddenimports += collect_submodules("uvicorn")
hiddenimports += [
    "uvicorn.loops.auto",
    "uvicorn.loops.uvloop",
    "uvicorn.protocols.http.auto",
    "uvicorn.protocols.http.h11_impl",
    "uvicorn.protocols.http.httptools_impl",
    "uvicorn.protocols.websockets.auto",
    "uvicorn.protocols.websockets.websockets_impl",
    "uvicorn.protocols.websockets.wsproto_impl",
    "uvicorn.lifespan.on",
    "uvicorn.lifespan.off",
]


a = Analysis(
    ["lumen_ai/main.py"],
    pathex=[],
    binaries=binaries,
    datas=datas,
    hiddenimports=hiddenimports,
    hookspath=[],
    hooksconfig={},
    runtime_hooks=[],
    # Excluding test/dev-only packages keeps the bundle smaller.
    excludes=[
        "tkinter",
        "matplotlib",
        "IPython",
        "jupyter",
        "notebook",
        "pytest",
        "mypy",
        "ruff",
        # CUDA wheels would balloon the bundle; we only need CPU/Metal.
        "torch.cuda",
        "torch.backends.cuda",
    ],
    noarchive=False,
    optimize=0,
)

pyz = PYZ(a.pure)

exe = EXE(
    pyz,
    a.scripts,
    [],
    exclude_binaries=True,
    name="lumen-sidecar",
    debug=False,
    bootloader_ignore_signals=False,
    strip=False,
    upx=False,            # UPX-compressed binaries trigger antivirus alarms
    console=True,         # sidecar prints LUMEN_PORT=… to stdout
    disable_windowed_traceback=False,
    target_arch=None,     # native arch — overridden in CI for cross-builds
    codesign_identity=None,
    entitlements_file=None,
)

coll = COLLECT(
    exe,
    a.binaries,
    a.datas,
    strip=False,
    upx=False,
    upx_exclude=[],
    name="lumen-sidecar",
)
