# PyInstaller spec for the Lumen sidecar (brief 0006, updated brief 0007).
#
# Sidecar now owns diarize + summarize only. Live ASR runs in-process via
# whisper-rs on the Rust side — faster_whisper / ctranslate2 removed.
#
# Produces `dist/lumen-sidecar/lumen-sidecar` (one-dir, not one-file).
#
# Build:
#   pyinstaller --noconfirm lumen-sidecar.spec

# ruff: noqa: F821, E501

from pathlib import Path

from PyInstaller.utils.hooks import collect_all, collect_submodules


def _spec_parent() -> Path:
    """Directory containing `lumen-sidecar.spec`.

    PyInstaller runs the spec via ``exec()`` without defining ``__file__``.
    Use ``SPECPATH`` / ``SPEC`` (injected by PyInstaller — see "Using Spec Files")
    or fall back to the current working directory (CI uses ``apps/sidecar``).
    """
    try:
        return Path(__file__).resolve().parent
    except NameError:
        sp = globals().get("SPECPATH")
        if sp:
            return Path(sp).resolve()
        return Path.cwd().resolve()


def _collect(pkg: str):
    datas, binaries, hiddenimports = collect_all(pkg)
    return datas, binaries, hiddenimports


_pkgs = [
    # faster_whisper / ctranslate2 removed — brief 0007
    "pyannote",            # diarization configs + pipeline yaml
    "pyannote.audio",      # speaker embedding model wrappers
    "torch",               # CPU torch + Metal backend on Apple Silicon
    "torchaudio",          # mel-spectrogram ops used by pyannote
    "scipy",               # pyannote/speechbrain signal processing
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

# Editable recap prompts (Markdown) loaded at runtime by `lumen_ai.prompts.load`.
_prompt_lib = _spec_parent() / "lumen_ai" / "prompt_library"
if _prompt_lib.is_dir():
    datas.append((_prompt_lib, "lumen_ai/prompt_library"))

# LLM clients are imported lazily inside provider modules — Analysis would miss them.
for _extra in ("google.generativeai", "openai", "anthropic", "ollama"):
    try:
        d, b, h = _collect(_extra)
        datas += d
        binaries += b
        hiddenimports += h
    except Exception:
        pass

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
