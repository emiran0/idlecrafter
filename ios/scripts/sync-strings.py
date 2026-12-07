#!/usr/bin/env python3
"""Keeps the String Catalogs in step with the code (IOS §8, ios/CLAUDE.md).

Xcode extracts every localizable string at build time into `.stringsdata` files (keys with
their format specifiers, e.g. `Level %lld`). This merges them into the catalogs:

- every string goes into the app's `IdleCrafter/Localizable.xcstrings`: SwiftUI's `Text("…")`
  and `String(localized:)` without a bundle resolve in the main bundle, even inside packages,
  so that's where translations have to live;
- strings from packages that ship their own catalog (Core, DesignSystem, AuthFeature, for
  their `bundle: .module` lookups) also go into that package's catalog.

New keys are added; keys no longer in the code are marked stale (Xcode's convention), never
deleted. Usage, after a build into ios/.build/DerivedData:
    scripts/sync-strings.py          # write
    scripts/sync-strings.py --check  # exit 1 if a catalog is missing a key (CI)
"""
import json
import pathlib
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
DERIVED = ROOT / ".build" / "DerivedData" / "Build" / "Intermediates.noindex"
APP = ROOT / "IdleCrafter" / "Localizable.xcstrings"
OWN = {
    "Core": ROOT / "Packages/Core/Sources/Core/Resources/Localizable.xcstrings",
    "DesignSystem": ROOT / "Packages/DesignSystem/Sources/DesignSystem/Resources/Localizable.xcstrings",
    "AuthFeature": ROOT / "Packages/Features/AuthFeature/Sources/AuthFeature/Resources/Localizable.xcstrings",
}


def extracted():
    """{catalog path: {key: comment}} from every non-test .stringsdata (one arch is enough)."""
    out = {}
    for f in DERIVED.rglob("*.stringsdata"):
        parts = f.parts
        if "arm64" not in parts or any(p.endswith(("Tests.build", "Tests-p.build")) for p in parts):
            continue
        data = json.loads(f.read_text())
        src = data.get("source", "")
        if "/Tests/" in src or "UITests" in src or not src.startswith(str(ROOT)):
            continue
        module = next((m for m in OWN if f"Packages/{m}/" in src or f"Features/{m}/" in src), None)
        targets = [APP] + ([OWN[module]] if module else [])
        for entry in data.get("tables", {}).get("Localizable", []):
            for t in targets:
                out.setdefault(t, {})[entry["key"]] = entry.get("comment")
    return out


def xcode_json(value, indent=0):
    """JSON the way Xcode writes catalogs (`"key" : value`, sorted, empty objects on two
    lines), so syncing doesn't reformat files Xcode also edits."""
    pad = "  " * indent
    if isinstance(value, dict):
        if not value:
            return "{\n\n" + pad + "}"
        items = [f'{pad}  {json.dumps(k, ensure_ascii=False)} : {xcode_json(v, indent + 1)}' for k, v in sorted(value.items())]
        return "{\n" + ",\n".join(items) + "\n" + pad + "}"
    if isinstance(value, list):
        if not value:
            return "[\n\n" + pad + "]"
        items = [f"{pad}  {xcode_json(v, indent + 1)}" for v in value]
        return "[\n" + ",\n".join(items) + "\n" + pad + "]"
    return json.dumps(value, ensure_ascii=False)


def main():
    check = "--check" in sys.argv
    found = extracted()
    if not found:
        sys.exit("no .stringsdata found: build the app first (scripts/test.sh or xcodebuild build)")
    missing = 0
    for path in [APP, *OWN.values()]:
        catalog = json.loads(path.read_text())
        strings = catalog.setdefault("strings", {})
        keys = found.get(path, {})
        for key, comment in sorted(keys.items()):
            if key not in strings:
                missing += 1
                if check:
                    print(f"missing in {path.relative_to(ROOT)}: {key!r}")
                strings[key] = {"comment": comment} if comment else {}
            elif strings[key].get("extractionState") == "stale":
                strings[key].pop("extractionState")
        for key, value in strings.items():
            if key not in keys and value.get("extractionState") != "manual":
                value["extractionState"] = "stale"
        if not check:
            path.write_text(xcode_json(catalog))
    if check and missing:
        sys.exit(f"{missing} string(s) missing from the catalogs: run ios/scripts/sync-strings.py")
    print(f"catalogs in step ({sum(len(v) for v in found.values())} strings)")


if __name__ == "__main__":
    main()
