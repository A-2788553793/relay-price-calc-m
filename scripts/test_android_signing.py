#!/usr/bin/env python3
"""Signing regressions; use ephemeral TEST keys, never need an Android build."""
import base64
import contextlib
import io
import hashlib
import importlib.util
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch
import zipfile

ROOT = Path(__file__).resolve().parent.parent
spec = importlib.util.spec_from_file_location("android_signing", ROOT / "scripts/android-signing.py")
signing = importlib.util.module_from_spec(spec)
spec.loader.exec_module(signing)


class SigningTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        if not shutil.which("keytool"):
            raise unittest.SkipTest("JDK keytool is required for ephemeral signing tests")
        cls.temporary = tempfile.TemporaryDirectory(prefix="relay-signing-tests-")
        cls.addClassCleanup(cls.temporary.cleanup)
        cls.root = Path(cls.temporary.name)
        cls.password = "ephemeral TEST password only"
        cls.alias = "nondefault-test-alias"
        cls.keystore = cls.root / "test-only.p12"
        env = os.environ.copy()
        env["ANDROID_KEYSTORE_PASSWORD"] = cls.password
        subprocess.run([
            "keytool", "-genkeypair", "-noprompt", "-storetype", "PKCS12",
            "-keystore", str(cls.keystore), "-alias", cls.alias,
            "-storepass:env", "ANDROID_KEYSTORE_PASSWORD", "-keypass:env", "ANDROID_KEYSTORE_PASSWORD",
            "-keyalg", "RSA", "-keysize", "2048", "-validity", "2",
            "-dname", "CN=EPHEMERAL TEST ONLY - NEVER DISTRIBUTE",
        ], env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE, check=True)
        cls.fingerprint = signing.certificate_fingerprint(cls.keystore, cls.password, cls.alias)
        cls.values = {
            "ANDROID_KEYSTORE_BASE64": base64.b64encode(cls.keystore.read_bytes()).decode(),
            "ANDROID_KEYSTORE_PASSWORD": cls.password,
            "ANDROID_KEY_ALIAS": cls.alias,
            "ANDROID_SIGNING_CERT_SHA256": cls.fingerprint,
        }

    def environment(self, changes=None):
        # Never pass real signing inputs from the local environment to tests.
        values = {key: value for key, value in os.environ.items() if key not in signing.SIGNING_VARIABLES}
        values.update(self.values)
        values.update(changes or {})
        return patch.dict(os.environ, values, clear=True)

    def test_missing_and_partial_inputs_fail_closed(self):
        for missing in (signing.SIGNING_VARIABLES, *[(key,) for key in signing.SIGNING_VARIABLES]):
            with self.subTest(missing=missing), self.environment(dict.fromkeys(missing, "")), \
                    self.assertRaisesRegex(signing.SigningError, "No disposable signing fallback"):
                signing.prepare(self.root / "missing.p12")
        self.assertFalse((self.root / "missing.p12").exists())

    def test_invalid_fingerprint_and_base64(self):
        for changes in ({"ANDROID_SIGNING_CERT_SHA256": "not a digest"},
                        {"ANDROID_KEYSTORE_BASE64": "not base64!"},
                        {"ANDROID_KEYSTORE_BASE64": "   "}):
            with self.subTest(changes=list(changes)), self.environment(changes), \
                    self.assertRaises(signing.SigningError):
                signing.prepare(self.root / "invalid.p12")
            self.assertFalse((self.root / "invalid.p12").exists())

    def test_invalid_keystore_password_alias_or_pin_cleans_up(self):
        for changes in ({"ANDROID_KEYSTORE_BASE64": base64.b64encode(b"not a keystore").decode()},
                        {"ANDROID_KEYSTORE_PASSWORD": "wrong test password"},
                        {"ANDROID_KEY_ALIAS": "nonexistent-alias"},
                        {"ANDROID_SIGNING_CERT_SHA256": "0" * 64}):
            with self.subTest(changes=list(changes)), self.environment(changes), \
                    self.assertRaises(signing.SigningError):
                signing.prepare(self.root / "invalid.p12")
            self.assertFalse((self.root / "invalid.p12").exists())

    def test_repeated_restore_reuses_identity_and_refuses_overwrite(self):
        colon_pin = ":".join(self.fingerprint[i:i + 2].upper() for i in range(0, 64, 2))
        with self.environment({"ANDROID_SIGNING_CERT_SHA256": colon_pin}):
            for i in range(2):
                output = self.root / f"restored-{i}.p12"
                self.assertEqual(signing.prepare(output), self.fingerprint)
                self.assertEqual(output.read_bytes(), self.keystore.read_bytes())
                if os.name != "nt":
                    self.assertEqual(output.stat().st_mode & 0o777, 0o600)
                with self.assertRaises(FileExistsError):
                    signing.prepare(output)
                self.assertEqual(output.read_bytes(), self.keystore.read_bytes())
                output.unlink()

    def test_certificate_only_alias_is_not_a_signing_key(self):
        cert = self.root / "test.der"
        cert.write_bytes(signing.private_command([
            "keytool", "-exportcert", "-keystore", str(self.keystore),
            "-storepass:env", "ANDROID_KEYSTORE_PASSWORD", "-alias", self.alias,
        ], self.password))
        trusted = self.root / "trusted-only.p12"
        signing.private_command([
            "keytool", "-importcert", "-noprompt", "-storetype", "PKCS12",
            "-keystore", str(trusted), "-storepass:env", "ANDROID_KEYSTORE_PASSWORD",
            "-alias", self.alias, "-file", str(cert),
        ], self.password)
        with self.environment({"ANDROID_KEYSTORE_BASE64": base64.b64encode(trusted.read_bytes()).decode()}), \
                self.assertRaisesRegex(signing.SigningError, "private-key entry"):
            signing.prepare(self.root / "certificate-only.p12")
        self.assertFalse((self.root / "certificate-only.p12").exists())

    def test_tool_failure_does_not_disclose_inputs(self):
        failure = subprocess.CompletedProcess([], 1, self.password.encode(), self.values["ANDROID_KEYSTORE_BASE64"].encode())
        with self.environment(), patch.object(signing.subprocess, "run", return_value=failure), \
                self.assertRaises(signing.SigningError) as error:
            signing.private_command(["test", self.alias], self.password)
        self.assertNotIn(self.password, str(error.exception))
        self.assertNotIn(self.values["ANDROID_KEYSTORE_BASE64"], str(error.exception))
        self.assertNotIn(self.alias, str(error.exception))

    def test_tool_receives_only_needed_password(self):
        success = subprocess.CompletedProcess([], 0, b"", b"")
        with self.environment(), patch.object(signing.subprocess, "run", return_value=success) as run:
            signing.private_command(["test"], self.password)
            env = run.call_args.kwargs["env"]
            self.assertEqual(env["ANDROID_KEYSTORE_PASSWORD"], self.password)
            self.assertTrue(all(key not in env for key in signing.SIGNING_VARIABLES if key != "ANDROID_KEYSTORE_PASSWORD"))
            signing.private_command(["verify-test"])
            self.assertTrue(all(key not in run.call_args.kwargs["env"] for key in signing.SIGNING_VARIABLES))

    def test_signing_failure_and_certificate_mismatch_remove_output(self):
        output = self.root / "failed.apk"
        for fail in (True, False):
            def tool(command, password=None):
                if "sign" in command:
                    output.write_bytes(b"not distributable")
                    if fail:
                        raise signing.SigningError("Simulated sign failure")
                    return b""
                return b"Signer #1 certificate SHA-256 digest: " + b"0" * 64 + b"\n"
            with self.subTest(fail=fail), self.environment(), \
                    patch.object(signing, "certificate_fingerprint", return_value=self.fingerprint), \
                    patch.object(signing, "private_command", side_effect=tool), \
                    self.assertRaises(signing.SigningError):
                signing.sign(self.keystore, self.root / "input.apk", output, ["apksigner"])
            self.assertFalse(output.exists())

    def test_two_real_apks_reuse_fixed_certificate(self):
        sdk = os.environ.get("ANDROID_HOME")
        signer = Path(sdk) / "build-tools/35.0.0/lib/apksigner.jar" if sdk else None
        if not signer or not signer.is_file() or not shutil.which("java"):
            self.skipTest("Set ANDROID_HOME to run the real apksigner test (no Android build needed)")
        unsigned = self.root / "synthetic-unsigned.apk"
        with zipfile.ZipFile(unsigned, "w") as archive:
            archive.writestr("AndroidManifest.xml", b"Synthetic fixture; min SDK is supplied on command line")
            archive.writestr("assets/test.txt", b"Never distribute this test archive")
        with self.environment():
            for i in range(2):
                output = self.root / f"signed-{i}.apk"
                self.assertEqual(signing.sign(self.keystore, unsigned, output,
                                              ["java", "-jar", str(signer)]), self.fingerprint)
                verification = signing.private_command([
                    "java", "-jar", str(signer), "verify", "--min-sdk-version", "26", "--print-certs", str(output)])
                self.assertIn(self.fingerprint.encode(), verification)


class SetupSafetyTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        setup_spec = importlib.util.spec_from_file_location("setup_android_signing", ROOT / "scripts/setup-android-signing.py")
        cls.setup = importlib.util.module_from_spec(setup_spec)
        setup_spec.loader.exec_module(cls.setup)

    def command(self, *args, passwords=("ephemeral setup TEST password",)):
        output = io.StringIO()
        with patch.object(sys, "argv", ["setup-android-signing.py", *args]), \
                patch.object(self.setup.getpass, "getpass", side_effect=passwords), \
                contextlib.redirect_stdout(output), contextlib.redirect_stderr(output):
            result = self.setup.main()
        return result, output.getvalue()

    def test_create_refuses_repository_and_existing_keystore(self):
        with patch.object(self.setup.subprocess, "run") as run:
            result, output = self.command("create", "--directory", str(ROOT))
            self.assertEqual(result, 1)
            self.assertIn("inside the repository", output)
            run.assert_not_called()
            with tempfile.TemporaryDirectory(prefix="signing-setup-test-") as tmp:
                existing = Path(tmp) / "relay-price-calc-m.p12"
                existing.write_bytes(b"never overwrite this fixture")
                result, output = self.command("create", "--directory", tmp,
                                              passwords=("ephemeral setup TEST password",) * 2)
                self.assertEqual(result, 1)
                self.assertIn("overwrite", output)
                self.assertEqual(existing.read_bytes(), b"never overwrite this fixture")
                run.assert_not_called()

    def test_create_aborts_if_terminal_cannot_hide_password(self):
        def unsafe_prompt(prompt):
            import warnings
            warnings.warn("Cannot hide password", self.setup.getpass.GetPassWarning)
        output = io.StringIO()
        with tempfile.TemporaryDirectory(prefix="signing-setup-test-") as tmp, \
                patch.object(sys, "argv", ["setup-android-signing.py", "create", "--directory", tmp]), \
                patch.object(self.setup.getpass, "getpass", side_effect=unsafe_prompt), \
                patch.object(self.setup.subprocess, "run") as run, \
                contextlib.redirect_stderr(output):
            self.assertEqual(self.setup.main(), 1)
            self.assertIn("hidden password", output.getvalue())
            self.assertEqual(list(Path(tmp).iterdir()), [])
            run.assert_not_called()

    def test_upload_requires_exact_confirmation_and_uses_stdin(self):
        # Stub every command. This test NEVER creates a key or contacts GitHub.
        certificate = b"setup fixture certificate"
        def tool(command, **kwargs):
            if "-list" in command:
                return subprocess.CompletedProcess(command, 0, b"Entry type: PrivateKeyEntry", b"")
            if "-exportcert" in command:
                return subprocess.CompletedProcess(command, 0, certificate, b"")
            return subprocess.CompletedProcess(command, 0, b"", b"")
        with tempfile.TemporaryDirectory(prefix="signing-setup-test-") as tmp:
            keystore = Path(tmp) / "existing-test.p12"
            keystore.write_bytes(b"setup fixture; not a private key")
            args = ("upload", "--keystore", str(keystore), "--alias", "setup-test-alias",
                    "--repo", "fixture-owner/fixture-repo")
            with patch.object(self.setup.subprocess, "run", side_effect=tool) as run, \
                    patch("builtins.input", return_value="no"):
                result, output = self.command(*args)
                self.assertEqual(result, 1)
                self.assertIn("cancelled", output)
                self.assertFalse(any(call.args[0][0] == "gh" for call in run.call_args_list))
            with patch.object(self.setup.subprocess, "run", side_effect=tool) as run, \
                    patch("builtins.input", return_value="fixture-owner/fixture-repo"):
                result, output = self.command(*args)
                self.assertEqual(result, 0)
                uploads = [call for call in run.call_args_list if call.args[0][0] == "gh"]
                self.assertEqual(len(uploads), 4)
                self.assertEqual([call.args[0][3] for call in uploads], list(signing.SIGNING_VARIABLES))
                self.assertTrue(all("--body" not in call.args[0] for call in uploads))
                self.assertEqual(uploads[0].kwargs["input"], base64.b64encode(keystore.read_bytes()))
                self.assertEqual(uploads[1].kwargs["input"], b"ephemeral setup TEST password")
                self.assertNotIn("ephemeral setup TEST password", output)
                self.assertNotIn(base64.b64encode(keystore.read_bytes()).decode(), output)


class BuildCleanupTests(unittest.TestCase):
    def test_ci_scopes_secrets_and_publishes_only_final_name(self):
        workflow = (ROOT / ".github/workflows/android.yml").read_text(encoding="utf-8")
        build_step = workflow.index("      - name: Build and verify persistently signed arm64 APK")
        upload_step = workflow.index("      - name: Upload APK")
        for key in signing.SIGNING_VARIABLES:
            self.assertEqual(workflow.count("secrets." + key + " }}"), 1)
            self.assertIn("secrets." + key, workflow[build_step:upload_step])
        self.assertNotIn("dist/*.apk", workflow)
        self.assertIn("dist/relay-price-calc-m-arm64.apk", workflow)
        self.assertNotIn("-test-apk", workflow)

    @unittest.skipUnless(os.name == "posix", "Linux shell integration fixtures")
    def test_build_failure_cleans_keystore_and_has_no_distributed_apk(self):
        bash = shutil.which("bash")
        if not bash:
            self.skipTest("Bash is required")
        # Only stub expensive/external tools. Exercise the real build shell,
        # prepare helper and EXIT cleanup without compiling Rust or Android code.
        for phase in ("missing", "invalid", "cargo"):
            with self.subTest(phase=phase), tempfile.TemporaryDirectory(prefix="signing-build-test-") as tmp:
                root = Path(tmp)
                (root / "scripts").mkdir()
                for name in ("build-android.sh", "android-signing.py"):
                    shutil.copyfile(ROOT / "scripts" / name, root / "scripts" / name)
                (root / "tmp").mkdir()
                (root / "bin").mkdir()
                (root / "dist").mkdir()
                (root / "dist/relay-price-calc-m-arm64.apk").write_bytes(b"stale APK")
                sdk = root / "sdk"
                tools = sdk / "build-tools/35.0.0"
                tools.mkdir(parents=True)
                (sdk / "platforms/android-34").mkdir(parents=True)
                (sdk / "platforms/android-34/android.jar").touch()
                clang = sdk / "ndk/28.2.13676358/toolchains/llvm/prebuilt/linux-x86_64/bin/clang"
                clang.parent.mkdir(parents=True)
                clang.touch(mode=0o700)
                def stub(path, body):
                    path.write_text("#!/usr/bin/env bash\nset -eu\n" + body, encoding="utf-8")
                    path.chmod(0o700)
                for name in ("aapt", "zipalign", "apksigner"):
                    stub(tools / name, "exit 97\n")
                stub(root / "bin/rustc", "printf 'rustc 1.90.0 (fixture)\\n'\n")
                stub(root / "bin/keytool", '''
if [[ " $* " == *" -genkeypair "* ]]; then exit 0; fi
if [[ " $* " == *" -exportcert "* ]]; then printf 'fixture certificate'; else printf 'Entry type: PrivateKeyEntry\\n'; fi
''')
                stub(root / "bin/cargo", '''
[[ -f "${CARGO_TARGET_DIR%/*}/release.p12" ]]
[[ -z "${ANDROID_KEYSTORE_BASE64-}${ANDROID_KEYSTORE_PASSWORD-}${ANDROID_KEY_ALIAS-}${ANDROID_SIGNING_CERT_SHA256-}" ]]
printf 'cargo-fixture-reached\\n'
exit 91
''')
                env = {key: value for key, value in os.environ.items() if key not in signing.SIGNING_VARIABLES}
                env.update(PATH=str(root / "bin") + os.pathsep + os.environ["PATH"],
                           ANDROID_HOME=str(sdk), TMPDIR=str(root / "tmp"))
                if phase != "missing":
                    env.update(ANDROID_KEYSTORE_BASE64=base64.b64encode(b"fixture keystore").decode(),
                               ANDROID_KEYSTORE_PASSWORD="NEVER-LOG-THIS-TEST-PASSWORD",
                               ANDROID_KEY_ALIAS="fixture-key",
                               ANDROID_SIGNING_CERT_SHA256=hashlib.sha256(b"fixture certificate").hexdigest())
                if phase == "invalid":
                    env["ANDROID_KEYSTORE_BASE64"] = "invalid!base64"
                result = subprocess.run([bash, str(root / "scripts/build-android.sh")], env=env,
                                        stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=30)
                self.assertNotEqual(result.returncode, 0)
                self.assertEqual(list((root / "tmp").iterdir()), [])
                self.assertFalse(list((root / "dist").glob("*.apk")))
                output = result.stdout + result.stderr
                self.assertNotIn(b"NEVER-LOG-THIS-TEST-PASSWORD", output)
                if phase == "cargo":
                    self.assertEqual(result.returncode, 91)
                    self.assertIn(b"cargo-fixture-reached", output)
                elif phase == "invalid":
                    self.assertIn(b"android_keystore_base64 is not valid base64", output.lower())
                else:
                    self.assertIn(b"signing", output.lower())


if __name__ == "__main__":
    unittest.main()
