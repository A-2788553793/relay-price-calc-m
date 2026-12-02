#!/usr/bin/env python3
"""Validate the persistent APK identity and sign without logging secret inputs."""
import argparse
import base64
import binascii
import hashlib
import os
from pathlib import Path
import re
import subprocess
import sys

SIGNING_VARIABLES = (
    "ANDROID_KEYSTORE_BASE64",
    "ANDROID_KEYSTORE_PASSWORD",
    "ANDROID_KEY_ALIAS",
    "ANDROID_SIGNING_CERT_SHA256",
)


class SigningError(Exception):
    """An error safe to display in build logs."""


def normalize_fingerprint(value):
    value = value.replace(":", "").strip().lower()
    if not re.fullmatch(r"[0-9a-f]{64}", value):
        raise SigningError("ANDROID_SIGNING_CERT_SHA256 must be a SHA-256 certificate fingerprint.")
    return value


def inputs(require_base64=True):
    required = SIGNING_VARIABLES if require_base64 else SIGNING_VARIABLES[1:]
    missing = [name for name in required if not os.environ.get(name)]
    if missing:
        raise SigningError("Missing signing inputs: " + ", ".join(missing)
                           + ". No disposable signing fallback is permitted.")
    fingerprint = normalize_fingerprint(os.environ["ANDROID_SIGNING_CERT_SHA256"])
    return os.environ["ANDROID_KEYSTORE_PASSWORD"], os.environ["ANDROID_KEY_ALIAS"], fingerprint


def private_command(command, password=None):
    # Never let tool diagnostics (or exception reprs) disclose signing inputs.
    env = {key: value for key, value in os.environ.items() if key not in SIGNING_VARIABLES}
    if password is not None:
        env["ANDROID_KEYSTORE_PASSWORD"] = password
    try:
        result = subprocess.run(command, env=env, stdout=subprocess.PIPE,
                                stderr=subprocess.PIPE, timeout=120, check=False)
    except (OSError, subprocess.TimeoutExpired):
        raise SigningError("Unable to run signing tool; check JDK 17 and Android build-tools.") from None
    if result.returncode:
        raise SigningError("Signing tool failed; check the keystore, password, alias and APK."
                           " Tool output was suppressed to protect signing inputs.")
    return result.stdout


def certificate_fingerprint(keystore, password, alias):
    common = ["keytool", "-J-Duser.language=en", "-J-Duser.country=US",
              "-keystore", str(keystore), "-storetype", "PKCS12",
              "-storepass:env", "ANDROID_KEYSTORE_PASSWORD", "-alias", alias]
    listing = private_command([*common, "-list", "-v"], password)
    if b"Entry type: PrivateKeyEntry" not in listing:
        raise SigningError("ANDROID_KEY_ALIAS must select a private-key entry, not a certificate-only entry.")
    certificate = private_command([*common, "-exportcert"], password)
    return hashlib.sha256(certificate).hexdigest()


def prepare(keystore):
    password, alias, expected = inputs()
    try:
        data = base64.b64decode("".join(os.environ["ANDROID_KEYSTORE_BASE64"].split()), validate=True)
    except (binascii.Error, ValueError):
        raise SigningError("ANDROID_KEYSTORE_BASE64 is not valid base64.") from None
    if not data:
        raise SigningError("ANDROID_KEYSTORE_BASE64 decoded to an empty keystore.")
    created = False
    try:
        # Exclusive creation also rejects an existing file or symlink.
        with keystore.open("xb") as output:
            created = True
            os.chmod(keystore, 0o600)
            output.write(data)
        actual = certificate_fingerprint(keystore, password, alias)
        if actual != expected:
            raise SigningError("Keystore certificate does not match ANDROID_SIGNING_CERT_SHA256.")
        return actual
    except BaseException:
        if created:
            keystore.unlink(missing_ok=True)
        raise


def sign(keystore, source, output, apksigner):
    password, alias, expected = inputs(require_base64=False)
    if output.exists():
        raise SigningError("Refusing to overwrite an existing signed APK.")
    if certificate_fingerprint(keystore, password, alias) != expected:
        raise SigningError("Keystore certificate does not match ANDROID_SIGNING_CERT_SHA256.")
    try:
        private_command([*apksigner, "sign", "--ks", str(keystore), "--ks-type", "PKCS12",
                         "--ks-key-alias", alias, "--ks-pass", "env:ANDROID_KEYSTORE_PASSWORD",
                         "--key-pass", "env:ANDROID_KEYSTORE_PASSWORD", "--min-sdk-version", "26",
                         "--v4-signing-enabled", "false", "--out", str(output), str(source)], password)
        verification = private_command([*apksigner, "verify", "--verbose", "--print-certs",
                                        "--min-sdk-version", "26", str(output)])
        fingerprints = re.findall(rb"^Signer #\d+ certificate SHA-256 digest: ([0-9a-fA-F]+)\s*$",
                                  verification, re.MULTILINE)
        if len(fingerprints) != 1 or fingerprints[0].decode().lower() != expected:
            raise SigningError("Final APK signer does not match ANDROID_SIGNING_CERT_SHA256.")
        return expected
    except BaseException:
        output.unlink(missing_ok=True)
        Path(str(output) + ".idsig").unlink(missing_ok=True)
        raise


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)
    restore = sub.add_parser("prepare", help="Restore and validate a keystore in a private temporary directory")
    restore.add_argument("keystore", type=Path)
    final = sub.add_parser("sign", help="Sign an aligned APK and verify its pinned certificate")
    final.add_argument("--keystore", type=Path, required=True)
    final.add_argument("--input", type=Path, required=True)
    final.add_argument("--output", type=Path, required=True)
    final.add_argument("--apksigner", required=True)
    args = parser.parse_args()
    try:
        if args.command == "prepare":
            fingerprint = prepare(args.keystore)
        else:
            fingerprint = sign(args.keystore, args.input, args.output, [args.apksigner])
    except (SigningError, OSError) as error:
        # OS errors can contain arbitrary input; show only curated messages.
        print(str(error) if isinstance(error, SigningError) else "Unable to read or write signing files.",
              file=sys.stderr)
        return 1
    print(fingerprint)  # A public certificate digest, never the keystore or password.
    return 0


if __name__ == "__main__":
    sys.exit(main())
