#!/usr/bin/env python3
"""Explicit, interactive setup; never called by CI or an ordinary APK build."""
import argparse
import base64
import getpass
import importlib.util
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import warnings

ROOT = Path(__file__).resolve().parent.parent


def run_private(command, **kwargs):
    try:
        return subprocess.run(command, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                              check=True, timeout=120, **kwargs).stdout
    except (OSError, subprocess.SubprocessError):
        raise ValueError("Setup command failed; tool output suppressed to protect signing material.") from None


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="action", required=True)
    create = sub.add_parser("create", help="Generate a new persistent PKCS12 outside the repository")
    create.add_argument("--directory", type=Path, required=True, help="Absolute private backup directory")
    create.add_argument("--alias", default="relay-price-calc-m")
    upload = sub.add_parser("upload", help="Explicitly upload an existing key to four GitHub Actions secrets")
    upload.add_argument("--keystore", type=Path, required=True)
    upload.add_argument("--alias", required=True)
    upload.add_argument("--repo", required=True, help="Explicit GitHub OWNER/REPO")
    args = parser.parse_args()
    try:
        private_path = args.directory if args.action == "create" else args.keystore
        if not private_path.is_absolute():
            raise ValueError("Use an absolute private path outside the repository.")
        private_path = private_path.resolve()
        if private_path == ROOT or ROOT in private_path.parents:
            raise ValueError("Never create or upload signing material from inside the repository.")
        # getpass otherwise falls back to echoing input on unsupported terminals.
        with warnings.catch_warnings():
            warnings.simplefilter("error", getpass.GetPassWarning)
            password = getpass.getpass("Keystore password (not saved or displayed): ")
            if args.action == "create" and getpass.getpass("Confirm password: ") != password:
                raise ValueError("The passwords do not match.")
        if len(password) < 12:
            raise ValueError("Use a keystore password of at least 12 characters.")
        # Import only the validation/command helpers; there is no automatic upload.
        spec = importlib.util.spec_from_file_location("android_signing", ROOT / "scripts/android-signing.py")
        signing = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(signing)
        if args.action == "create":
            private_path.mkdir(mode=0o700, parents=True, exist_ok=True)
            keystore = private_path / "relay-price-calc-m.p12"
            if keystore.exists() or keystore.is_symlink():
                raise ValueError("Refusing to overwrite an existing keystore.")
            # keytool cannot create into a reserved empty file. Generate inside a
            # fresh private directory, then copy with exclusive creation instead.
            with tempfile.TemporaryDirectory(prefix="signing-", dir=private_path) as tmp:
                generated = Path(tmp) / "new.p12"
                signing.private_command([
                    "keytool", "-genkeypair", "-noprompt", "-storetype", "PKCS12",
                    "-keystore", str(generated), "-alias", args.alias,
                    "-storepass:env", "ANDROID_KEYSTORE_PASSWORD",
                    "-keypass:env", "ANDROID_KEYSTORE_PASSWORD",
                    "-keyalg", "RSA", "-keysize", "3072", "-sigalg", "SHA256withRSA",
                    "-validity", "10000", "-dname", "CN=relay-price-calc-m Android signing"
                ], password)
                # Validate before making the user's permanent backup file.
                fingerprint = signing.certificate_fingerprint(generated, password, args.alias)
                created = False
                try:
                    with keystore.open("xb") as output:
                        created = True
                        os.chmod(keystore, 0o600)
                        output.write(generated.read_bytes())
                except BaseException:
                    if created:
                        keystore.unlink(missing_ok=True)
                    raise
            print("Created persistent PKCS12:", keystore)
            print("Signing certificate SHA-256:", fingerprint)
            print("Back up the keystore and password privately before uploading. Nothing was sent to GitHub.")
        else:
            if not private_path.is_file():
                raise ValueError("Keystore file not found.")
            fingerprint = signing.certificate_fingerprint(private_path, password, args.alias)
            # OWNER/REPO must be explicit, not inferred from a current remote.
            if not re.fullmatch(r"[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+", args.repo):
                raise ValueError("Use an explicit GitHub OWNER/REPO.")
            print("Repository:", args.repo)
            print("Signing certificate SHA-256:", fingerprint)
            confirmation = input("Upload/replace the FOUR signing secrets? Type OWNER/REPO exactly: ")
            if confirmation != args.repo:
                raise ValueError("Upload cancelled; no GitHub secrets were changed.")
            values = {
                "ANDROID_KEYSTORE_BASE64": base64.b64encode(private_path.read_bytes()).decode("ascii"),
                "ANDROID_KEYSTORE_PASSWORD": password,
                "ANDROID_KEY_ALIAS": args.alias,
                "ANDROID_SIGNING_CERT_SHA256": fingerprint,
            }
            print("Four secrets are updated sequentially; if an upload fails, rerun with the SAME key.")
            for name, value in values.items():
                # stdin, not --body: secrets never enter command-line arguments.
                run_private(["gh", "secret", "set", name, "--repo", args.repo], input=value.encode())
                print("Updated", name)
            print("Done. Backups and password remain your responsibility. No build was triggered.")
    except getpass.GetPassWarning:
        print("Use an interactive terminal that supports hidden password entry; nothing was created or uploaded.",
              file=sys.stderr)
        return 1
    except (ValueError, OSError, EOFError, KeyboardInterrupt) as error:
        message = str(error) if isinstance(error, ValueError) else "Setup cancelled or unable to access signing files."
        print(message, file=sys.stderr)
        return 1
    except Exception:
        # The imported SigningError is deliberately hidden from exception reprs.
        print("Signing validation failed; check the PKCS12, password and alias. No fallback key was used.", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
